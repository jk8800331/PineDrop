//! LAN P2P networking built on `iroh 1.7` (QUIC + TLS 1.3 E2EE) with
//! zero-config UDP multicast/broadcast peer discovery.
//!
//! Server relay remains cleanly reserved via `RelayConfig` (`LanOnly` by default).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::Path;
use std::str::FromStr;

use anyhow::{Context, Result};
use lan_im_proto::{
    decode_file_header, decode_frame, encode_file_header, encode_frame, ControlFrame,
    DiscoveryBeacon, FileStreamHeader, RelayConfig, RelayModeConfig, ALPN_CTRL, ALPN_FILE,
    DISCOVERY_MAGIC, DISCOVERY_MULTICAST_ADDR, DISCOVERY_PORT, MAX_CTRL_FRAME_SIZE,
    MAX_FILE_HEADER_SIZE,
};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::UdpSocket;

#[cfg(feature = "iroh-net")]
use iroh::{
    endpoint::{presets, Connection, RelayMode},
    Endpoint, EndpointAddr, EndpointId, RelayUrl, SecretKey, TransportAddr,
};

/// Discovered beacon paired with the sender's real LAN IP address.
#[derive(Debug, Clone)]
pub struct DiscoveredPeer {
    pub beacon: DiscoveryBeacon,
    pub ip: IpAddr,
}

impl DiscoveredPeer {
    pub fn quic_addr(&self) -> SocketAddr {
        SocketAddr::new(self.ip, self.beacon.quic_port)
    }
}

/// Bind a reusable UDP discovery socket listening on `0.0.0.0:DISCOVERY_PORT`
/// and joined to the LAN multicast group `224.0.0.167`.
pub fn bind_discovery_socket() -> Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .context("failed to create UDP discovery socket")?;
    socket.set_reuse_address(true)?;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let _ = socket.set_reuse_port(true);
    }
    socket.set_broadcast(true)?;
    socket.set_nonblocking(true)?;

    let bind_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT);
    socket
        .bind(&bind_addr.into())
        .with_context(|| format!("failed to bind UDP discovery socket on {bind_addr}"))?;

    let mcast: Ipv4Addr = DISCOVERY_MULTICAST_ADDR.parse()?;
    let _ = socket.join_multicast_v4(&mcast, &Ipv4Addr::UNSPECIFIED);

    let std_udp: std::net::UdpSocket = socket.into();
    Ok(UdpSocket::from_std(std_udp)?)
}

/// Broadcast a `DiscoveryBeacon` to multicast, LAN broadcast, and localhost loopback
/// (so two local instances on the same PC can also discover each other immediately).
pub async fn send_beacon(socket: &UdpSocket, beacon: &DiscoveryBeacon) {
    let Ok(payload) = serde_json::to_vec(beacon) else {
        return;
    };
    let mcast: Ipv4Addr = DISCOVERY_MULTICAST_ADDR
        .parse()
        .unwrap_or(Ipv4Addr::new(224, 0, 0, 167));
    let targets = [
        SocketAddr::V4(SocketAddrV4::new(mcast, DISCOVERY_PORT)),
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT)),
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, DISCOVERY_PORT)),
    ];
    for target in targets {
        let _ = socket.send_to(&payload, target).await;
    }
}

/// Send a unicast discovery probe directly to a target LAN IP (for networks blocking broadcast/multicast).
pub async fn send_beacon_to(socket: &UdpSocket, beacon: &DiscoveryBeacon, ip: IpAddr) {
    let Ok(payload) = serde_json::to_vec(beacon) else {
        return;
    };
    let target = SocketAddr::new(ip, DISCOVERY_PORT);
    let _ = socket.send_to(&payload, target).await;
}

/// Best-effort local IPv4 address used for LAN connectivity hints and QR codes.
pub fn detect_local_ipv4() -> Option<IpAddr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() => Some(IpAddr::V4(v4)),
        _ => None,
    }
}

/// Parse an incoming UDP datagram into a `DiscoveredPeer` if it matches our magic.
pub fn parse_beacon(bytes: &[u8], from: SocketAddr) -> Option<DiscoveredPeer> {
    let beacon: DiscoveryBeacon = serde_json::from_slice(bytes).ok()?;
    if beacon.magic != DISCOVERY_MAGIC || beacon.quic_port == 0 || beacon.endpoint_id.is_empty() {
        return None;
    }
    Some(DiscoveredPeer {
        beacon,
        ip: from.ip(),
    })
}

/// Write a length-prefixed `ControlFrame` to an async stream.
pub async fn write_ctrl_frame<W: AsyncWrite + Unpin>(
    stream: &mut W,
    frame: &ControlFrame,
) -> Result<()> {
    let bytes = encode_frame(frame, MAX_CTRL_FRAME_SIZE)?;
    stream.write_all(&bytes).await?;
    Ok(())
}

/// Read a single length-prefixed `ControlFrame` from an async stream.
pub async fn read_ctrl_frame<R: AsyncRead + Unpin>(stream: &mut R) -> Result<ControlFrame> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_CTRL_FRAME_SIZE {
        anyhow::bail!("control frame too large: {len}");
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await?;
    Ok(decode_frame(&body)?)
}

/// Write a length-prefixed `FileStreamHeader` to an async stream.
pub async fn write_file_header<W: AsyncWrite + Unpin>(
    stream: &mut W,
    header: &FileStreamHeader,
) -> Result<()> {
    let bytes = encode_file_header(header)?;
    stream.write_all(&bytes).await?;
    Ok(())
}

/// Read a length-prefixed `FileStreamHeader` from an async stream.
pub async fn read_file_header<R: AsyncRead + Unpin>(stream: &mut R) -> Result<FileStreamHeader> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_FILE_HEADER_SIZE {
        anyhow::bail!("file header too large: {len}");
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await?;
    Ok(decode_file_header(&body)?)
}

/// Load or generate a persistent 32-byte Ed25519 identity key for `iroh`.
#[cfg(feature = "iroh-net")]
pub async fn load_or_create_secret_key(data_dir: &Path) -> Result<SecretKey> {
    tokio::fs::create_dir_all(data_dir).await?;
    let key_path = data_dir.join("identity.key");
    if let Ok(bytes) = tokio::fs::read(&key_path).await {
        if bytes.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Ok(SecretKey::from_bytes(&arr));
        }
    }
    let secret = SecretKey::generate();
    tokio::fs::write(&key_path, secret.to_bytes()).await?;
    Ok(secret)
}

/// Handle wrapping the active `iroh::Endpoint`.
#[cfg(feature = "iroh-net")]
#[derive(Clone)]
pub struct IrohNode {
    pub endpoint: Endpoint,
    pub endpoint_id: String,
    pub quic_port: u16,
    pub relay: RelayConfig,
}

#[cfg(feature = "iroh-net")]
impl IrohNode {
    pub async fn bind(data_dir: &Path, relay: RelayConfig) -> Result<Self> {
        let secret_key = load_or_create_secret_key(data_dir).await?;
        let relay_mode = match relay.mode {
            RelayModeConfig::LanOnly => RelayMode::Disabled,
            RelayModeConfig::Hybrid | RelayModeConfig::RelayOnly => {
                let parsed: Vec<RelayUrl> = relay
                    .relay_urls
                    .iter()
                    .filter_map(|u| u.parse().ok())
                    .collect();
                if parsed.is_empty() {
                    RelayMode::Disabled
                } else {
                    RelayMode::custom(parsed)
                }
            }
        };

        let endpoint = Endpoint::builder(presets::Minimal)
            .secret_key(secret_key)
            .relay_mode(relay_mode)
            .alpns(vec![ALPN_CTRL.to_vec(), ALPN_FILE.to_vec()])
            .bind()
            .await
            .context("failed to bind iroh QUIC endpoint")?;

        let endpoint_id = endpoint.id().to_string();
        let quic_port = endpoint
            .bound_sockets()
            .into_iter()
            .find(|s| s.is_ipv4())
            .or_else(|| endpoint.bound_sockets().into_iter().next())
            .map(|s| s.port())
            .unwrap_or(0);

        tracing::info!(%endpoint_id, quic_port, "bound iroh LAN endpoint");

        Ok(Self {
            endpoint,
            endpoint_id,
            quic_port,
            relay,
        })
    }

    pub async fn connect_alpn(
        &self,
        peer_id_str: &str,
        direct_addr: SocketAddr,
        alpn: &[u8],
    ) -> Result<Connection> {
        let peer_id = EndpointId::from_str(peer_id_str)
            .with_context(|| format!("invalid peer EndpointId: {peer_id_str}"))?;
        let addr = EndpointAddr::from_parts(peer_id, [TransportAddr::Ip(direct_addr)]);
        let conn = self
            .endpoint
            .connect(addr, alpn)
            .await
            .with_context(|| format!("failed to connect to {peer_id_str} at {direct_addr}"))?;
        Ok(conn)
    }
}

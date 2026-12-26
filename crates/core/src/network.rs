//! LAN P2P networking built on `iroh 1.7` (QUIC + TLS 1.3 E2EE) with
//! zero-config UDP multicast/broadcast peer discovery.
//!
//! Server relay remains cleanly reserved via `RelayConfig` (`LanOnly` by default).

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::Path;
use std::str::FromStr;

use anyhow::{Context, Result};
use lan_im_proto::{
    decode_file_header, decode_file_trailer, decode_frame, encode_file_header, encode_file_trailer,
    encode_frame, ControlFrame, DiscoveryBeacon, FileStreamHeader, FileStreamTrailer, RelayConfig,
    RelayModeConfig, ALPN_CTRL, ALPN_FILE, DISCOVERY_MAGIC, DISCOVERY_MULTICAST_ADDR,
    DISCOVERY_PORT, MAX_CTRL_FRAME_SIZE, MAX_FILE_HEADER_SIZE, MAX_FILE_TRAILER_SIZE,
};
use netdev::interface::types::InterfaceType;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, SockRef, Socket, Type};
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

/// Active physical LAN IPv4 address paired with its subnet directed broadcast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LanDiscoveryTarget {
    ip: Ipv4Addr,
    broadcast: Option<Ipv4Addr>,
}

fn directed_broadcast_v4(ip: Ipv4Addr, prefix_len: u8) -> Option<Ipv4Addr> {
    if prefix_len >= 31 {
        return None;
    }
    let mask = if prefix_len == 0 {
        0
    } else {
        u32::MAX << (32 - prefix_len)
    };
    let bcast = Ipv4Addr::from(u32::from(ip) | !mask);
    if bcast == ip || bcast.is_unspecified() || bcast.is_loopback() || bcast.is_multicast() {
        return None;
    }
    Some(bcast)
}

fn is_virtual_interface(iface: &netdev::Interface) -> bool {
    let type_virtual = matches!(
        iface.if_type,
        InterfaceType::Tunnel
            | InterfaceType::ProprietaryVirtual
            | InterfaceType::Ppp
            | InterfaceType::Slip
            | InterfaceType::Bridge
    );
    let name_virtual = is_virtual_label(&iface.name)
        || iface.friendly_name.as_deref().is_some_and(is_virtual_label)
        || iface.description.as_deref().is_some_and(is_virtual_label);
    iface.is_tun() || !iface.is_physical() || type_virtual || name_virtual
}

/// Enumerate active, non-virtual physical LAN IPv4 interfaces for multicast/broadcast discovery.
fn list_lan_discovery_targets() -> Vec<LanDiscoveryTarget> {
    let mut seen = HashSet::new();
    let mut targets = Vec::new();

    for iface in netdev::get_interfaces() {
        if !iface.is_up() || iface.is_loopback() || is_virtual_interface(&iface) {
            continue;
        }
        for net in iface.ipv4 {
            let ip = net.addr();
            if !is_selectable_ipv4(ip)
                || is_benchmark_ipv4(ip)
                || is_cgnat_ipv4(ip)
                || !seen.insert(ip)
            {
                continue;
            }
            targets.push(LanDiscoveryTarget {
                ip,
                broadcast: directed_broadcast_v4(ip, net.prefix_len()),
            });
        }
    }

    targets
}

/// Bind a reusable UDP discovery socket listening on `0.0.0.0:DISCOVERY_PORT`
/// and joined to the LAN multicast group `224.0.0.167` on every physical LAN
/// IPv4 interface (preventing TUN/VPN adapters from hijacking discovery).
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
    let targets = list_lan_discovery_targets();
    let mut joined_any = false;
    for target in &targets {
        match socket.join_multicast_v4(&mcast, &target.ip) {
            Ok(()) => {
                joined_any = true;
                tracing::debug!(interface_ip = %target.ip, %mcast, "joined discovery multicast group");
            }
            Err(err) => {
                tracing::debug!(interface_ip = %target.ip, ?err, "failed to join discovery multicast group");
            }
        }
    }
    if !joined_any {
        let _ = socket.join_multicast_v4(&mcast, &Ipv4Addr::UNSPECIFIED);
    }

    let std_udp: std::net::UdpSocket = socket.into();
    Ok(UdpSocket::from_std(std_udp)?)
}

/// Broadcast a `DiscoveryBeacon` to multicast (explicitly per physical LAN
/// interface), subnet directed broadcasts, limited broadcast, and localhost
/// loopback (so two local instances on the same PC discover each other).
/// Returns the error of the last LAN send when the burst attempted to reach the
/// LAN and every attempt failed (`None` when at least one got through). All
/// attempts failing with `HostUnreachable` on macOS means the "Local Network"
/// permission was denied, which also blocks QUIC to LAN peers.
pub async fn send_beacon(socket: &UdpSocket, beacon: &DiscoveryBeacon) -> Option<std::io::Error> {
    let Ok(payload) = serde_json::to_vec(beacon) else {
        return None;
    };
    let mcast: Ipv4Addr = DISCOVERY_MULTICAST_ADDR
        .parse()
        .unwrap_or(Ipv4Addr::new(224, 0, 0, 167));
    let mcast_target = SocketAddr::V4(SocketAddrV4::new(mcast, DISCOVERY_PORT));
    let targets = list_lan_discovery_targets();
    let mut sent_directed = HashSet::new();
    let mut lan_sends = BeaconSendStats::default();

    if targets.is_empty() {
        lan_sends.record(socket.send_to(&payload, mcast_target).await);
    } else {
        let sock_ref = SockRef::from(socket);
        for target in &targets {
            // Re-ensure membership after sleep/wake or interface reconnects.
            let _ = sock_ref.join_multicast_v4(&mcast, &target.ip);
            if sock_ref.set_multicast_if_v4(&target.ip).is_ok() {
                lan_sends.record(socket.send_to(&payload, mcast_target).await);
            }
            if let Some(bcast) = target.broadcast {
                if sent_directed.insert(bcast) {
                    let bcast_target = SocketAddr::V4(SocketAddrV4::new(bcast, DISCOVERY_PORT));
                    lan_sends.record(socket.send_to(&payload, bcast_target).await);
                }
            }
        }
    }

    // Limited broadcast is a LAN send; loopback only serves local instances.
    let fallback_targets = [
        (
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, DISCOVERY_PORT)),
            true,
        ),
        (
            SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, DISCOVERY_PORT)),
            false,
        ),
    ];
    for (target, is_lan) in fallback_targets {
        let res = socket.send_to(&payload, target).await;
        if is_lan {
            lan_sends.record(res);
        } else {
            tracing::debug!(
                ?target,
                err = res.err().map(|e| e.to_string()),
                "loopback beacon send failed"
            );
        }
    }
    lan_sends.blocked_error()
}

/// Outcome of the LAN-directed sends inside one beacon burst.
#[derive(Default)]
struct BeaconSendStats {
    attempted: usize,
    failed: usize,
    last_error: Option<std::io::Error>,
}

impl BeaconSendStats {
    fn record(&mut self, res: std::io::Result<usize>) {
        self.attempted += 1;
        if let Err(err) = res {
            self.failed += 1;
            self.last_error = Some(err);
        }
    }

    /// `Some(err)` only when every LAN send failed, so a single flaky interface
    /// or a filtered broadcast type never raises a false alarm.
    fn blocked_error(self) -> Option<std::io::Error> {
        if self.attempted > 0 && self.failed == self.attempted {
            self.last_error
        } else {
            None
        }
    }
}

/// Send a unicast discovery probe directly to a target LAN IP (for networks blocking broadcast/multicast).
pub async fn send_beacon_to(socket: &UdpSocket, beacon: &DiscoveryBeacon, ip: IpAddr) {
    let Ok(payload) = serde_json::to_vec(beacon) else {
        return;
    };
    let target = SocketAddr::new(ip, DISCOVERY_PORT);
    if let Err(err) = socket.send_to(&payload, target).await {
        tracing::debug!(%target, %err, "unicast beacon probe failed");
    }
}

/// Selectable local IPv4 address with interface metadata for QR drop and manual connect.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalIpOption {
    /// IPv4 address string, e.g. `192.168.1.143`.
    pub ip: String,
    /// Human-readable interface label, e.g. `以太网`, `WLAN`, `en0`.
    pub interface_name: String,
    /// True when the interface looks like a TUN/VPN/VM virtual adapter.
    pub is_virtual: bool,
    /// True when the interface has a default gateway configured.
    pub has_gateway: bool,
    /// True for the single highest-ranked default LAN address.
    pub is_recommended: bool,
}

/// RFC 2544 benchmark range (`198.18.0.0/15`), commonly hijacked by Clash/Mihomo/Surge TUN fake-IP.
pub fn is_benchmark_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 198 && (b == 18 || b == 19)
}

/// CGNAT shared range (`100.64.0.0/10`), commonly used by Tailscale / carrier NAT.
pub fn is_cgnat_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..=127).contains(&b)
}

fn is_selectable_ipv4(ip: Ipv4Addr) -> bool {
    !ip.is_loopback()
        && !ip.is_unspecified()
        && !ip.is_link_local()
        && !ip.is_multicast()
        && !ip.is_broadcast()
}

fn lan_range_rank(ip: Ipv4Addr) -> u8 {
    let [a, b, ..] = ip.octets();
    if a == 192 && b == 168 {
        3
    } else if a == 10 {
        2
    } else if a == 172 && (16..=31).contains(&b) {
        1
    } else {
        0
    }
}

fn is_virtual_label(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const SUBSTRINGS: &[&str] = &[
        "host-only",
        "hyper-v",
        "sing-box",
        "virtual",
        "vmware",
        "virtualbox",
        "wintun",
        "mihomo",
        "clash",
        "tailscale",
        "zerotier",
        "wireguard",
        "openvpn",
        "vethernet",
        "loopback",
        "npcap",
    ];
    if SUBSTRINGS.iter().any(|s| lower.contains(s)) {
        return true;
    }
    const TOKENS: &[&str] = &[
        "tun", "tap", "utun", "awdl", "llw", "feth", "vbox", "vmnet", "docker", "wsl", "warp",
        "hamachi", "radmin", "singbox",
    ];
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| {
            TOKENS.iter().any(|k| {
                tok == *k
                    || tok.strip_prefix(k).is_some_and(|rest| {
                        !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
                    })
            })
        })
}

fn is_physical_lan_type(if_type: InterfaceType) -> bool {
    matches!(
        if_type,
        InterfaceType::Ethernet
            | InterfaceType::GigabitEthernet
            | InterfaceType::FastEthernetT
            | InterfaceType::FastEthernetFx
            | InterfaceType::Wireless80211
    )
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct ScoredLocalIp {
    ip: Ipv4Addr,
    interface_name: String,
    is_virtual: bool,
    has_gateway: bool,
    is_oper_up: bool,
    is_physical_type: bool,
}

impl ScoredLocalIp {
    fn sort_key(&self) -> (bool, bool, u8, bool, bool, bool) {
        (
            !self.is_virtual,
            !is_benchmark_ipv4(self.ip),
            lan_range_rank(self.ip),
            self.has_gateway,
            self.is_oper_up,
            self.is_physical_type,
        )
    }
}

fn rank_local_ips(mut candidates: Vec<ScoredLocalIp>) -> Vec<LocalIpOption> {
    candidates.sort_by(|a, b| {
        b.sort_key()
            .cmp(&a.sort_key())
            .then_with(|| a.ip.octets().cmp(&b.ip.octets()))
    });

    candidates
        .into_iter()
        .enumerate()
        .map(|(idx, c)| LocalIpOption {
            ip: c.ip.to_string(),
            interface_name: c.interface_name,
            is_virtual: c.is_virtual,
            has_gateway: c.has_gateway,
            is_recommended: idx == 0,
        })
        .collect()
}

/// Enumerate usable local IPv4 addresses across all active interfaces,
/// placing real LAN adapters ahead of virtual/TUN/VPN adapters.
pub fn list_local_ipv4_options() -> Vec<LocalIpOption> {
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();

    for iface in netdev::get_interfaces() {
        if !iface.is_up() || iface.is_loopback() {
            continue;
        }
        let label = iface
            .friendly_name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                iface
                    .description
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or(&iface.name)
            .to_string();

        let iface_virtual = is_virtual_interface(&iface);
        let has_gateway = iface.gateway.is_some();
        let is_oper_up = iface.is_oper_up();
        let is_physical_type = is_physical_lan_type(iface.if_type);

        for net in iface.ipv4 {
            let ip = net.addr();
            if !is_selectable_ipv4(ip) || !seen.insert(ip) {
                continue;
            }
            let is_virtual = iface_virtual || is_benchmark_ipv4(ip) || is_cgnat_ipv4(ip);
            candidates.push(ScoredLocalIp {
                ip,
                interface_name: label.clone(),
                is_virtual,
                has_gateway,
                is_oper_up,
                is_physical_type,
            });
        }
    }

    rank_local_ips(candidates)
}

/// Best-effort local IPv4 address used for LAN connectivity hints and QR codes.
/// Prefers real LAN interfaces over TUN/VPN fake-IP ranges such as `198.18.0.0/15`.
pub fn detect_local_ipv4() -> Option<IpAddr> {
    let options = list_local_ipv4_options();
    if let Some(best) = options
        .iter()
        .find(|opt| {
            opt.ip
                .parse::<Ipv4Addr>()
                .is_ok_and(|ip| !is_benchmark_ipv4(ip))
        })
        .or_else(|| options.first())
    {
        if let Ok(ip) = best.ip.parse::<Ipv4Addr>() {
            return Some(IpAddr::V4(ip));
        }
    }

    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if is_selectable_ipv4(v4) && !is_benchmark_ipv4(v4) => Some(IpAddr::V4(v4)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_physical_lan_over_tun_and_vm() {
        let ranked = rank_local_ips(vec![
            ScoredLocalIp {
                ip: Ipv4Addr::new(198, 18, 0, 1),
                interface_name: "Mihomo".into(),
                is_virtual: true,
                has_gateway: true,
                is_oper_up: true,
                is_physical_type: false,
            },
            ScoredLocalIp {
                ip: Ipv4Addr::new(192, 168, 56, 1),
                interface_name: "VirtualBox Host-Only Network".into(),
                is_virtual: true,
                has_gateway: false,
                is_oper_up: true,
                is_physical_type: true,
            },
            ScoredLocalIp {
                ip: Ipv4Addr::new(192, 168, 1, 143),
                interface_name: "以太网".into(),
                is_virtual: false,
                has_gateway: true,
                is_oper_up: true,
                is_physical_type: true,
            },
            ScoredLocalIp {
                ip: Ipv4Addr::new(192, 168, 1, 121),
                interface_name: "WLAN".into(),
                is_virtual: false,
                has_gateway: false,
                is_oper_up: true,
                is_physical_type: true,
            },
        ]);

        assert_eq!(ranked[0].ip, "192.168.1.143");
        assert!(ranked[0].is_recommended);
        assert_eq!(ranked[1].ip, "192.168.1.121");
        assert!(!ranked[1].is_recommended);
        assert_eq!(ranked[2].ip, "192.168.56.1");
        assert_eq!(ranked[3].ip, "198.18.0.1");
    }

    #[test]
    fn detects_virtual_adapter_names() {
        assert!(is_virtual_label("Mihomo"));
        assert!(is_virtual_label("VirtualBox Host-Only Network"));
        assert!(is_virtual_label("utun3"));
        assert!(is_virtual_label("wintun0"));
        assert!(is_virtual_label("vEthernet (WSL)"));
        assert!(!is_virtual_label("以太网"));
        assert!(!is_virtual_label("WLAN"));
        assert!(!is_virtual_label("en0"));
        assert!(!is_virtual_label("Wi-Fi"));
    }

    #[test]
    fn identifies_benchmark_and_cgnat_ranges() {
        assert!(is_benchmark_ipv4(Ipv4Addr::new(198, 18, 0, 1)));
        assert!(is_benchmark_ipv4(Ipv4Addr::new(198, 19, 255, 254)));
        assert!(!is_benchmark_ipv4(Ipv4Addr::new(192, 168, 1, 10)));
        assert!(is_cgnat_ipv4(Ipv4Addr::new(100, 64, 0, 1)));
        assert!(is_cgnat_ipv4(Ipv4Addr::new(100, 127, 255, 1)));
        assert!(!is_cgnat_ipv4(Ipv4Addr::new(100, 63, 255, 1)));
    }

    #[test]
    fn computes_subnet_directed_broadcast() {
        assert_eq!(
            directed_broadcast_v4(Ipv4Addr::new(192, 168, 1, 143), 24),
            Some(Ipv4Addr::new(192, 168, 1, 255))
        );
        assert_eq!(
            directed_broadcast_v4(Ipv4Addr::new(10, 20, 30, 40), 16),
            Some(Ipv4Addr::new(10, 20, 255, 255))
        );
        assert_eq!(
            directed_broadcast_v4(Ipv4Addr::new(172, 16, 5, 10), 22),
            Some(Ipv4Addr::new(172, 16, 7, 255))
        );
        assert_eq!(
            directed_broadcast_v4(Ipv4Addr::new(192, 168, 1, 1), 31),
            None
        );
        assert_eq!(
            directed_broadcast_v4(Ipv4Addr::new(192, 168, 1, 1), 32),
            None
        );
    }

    #[test]
    fn lan_discovery_targets_exclude_tun_and_virtual_ips() {
        let targets = list_lan_discovery_targets();
        for target in &targets {
            assert!(
                !is_benchmark_ipv4(target.ip),
                "unexpected TUN IP {target:?}"
            );
            assert!(!is_cgnat_ipv4(target.ip), "unexpected CGNAT IP {target:?}");
        }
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

/// Write a length-prefixed `FileStreamTrailer` to an async stream.
pub async fn write_file_trailer<W: AsyncWrite + Unpin>(
    stream: &mut W,
    trailer: &FileStreamTrailer,
) -> Result<()> {
    let bytes = encode_file_trailer(trailer)?;
    stream.write_all(&bytes).await?;
    Ok(())
}

/// Read the `FileStreamTrailer` following a file's bytes. Senders on an older protocol
/// finish the stream right after the data, so a clean end of stream yields `None`.
pub async fn read_file_trailer<R: AsyncRead + Unpin>(
    stream: &mut R,
) -> Result<Option<FileStreamTrailer>> {
    let mut len_buf = [0u8; 4];
    if stream.read(&mut len_buf[..1]).await? == 0 {
        return Ok(None);
    }
    stream.read_exact(&mut len_buf[1..]).await?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_FILE_TRAILER_SIZE {
        anyhow::bail!("file trailer too large: {len}");
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await?;
    Ok(Some(decode_file_trailer(&body)?))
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

/// QUIC flow-control windows sized for LAN bulk transfer.
///
/// The stock defaults assume a 100 ms RTT / 12.5 MB/s path and cap a single stream at 1.25 MiB in
/// flight. File bytes travel on one stream per file, so on a jittery Wi-Fi path that window caps a
/// transfer well below the link rate (measured 99 MB/s over a 144 MB/s path; 4 MiB reaches 137+).
///
/// Do not raise the stream window much further. `noq` keeps at most 1024 non-contiguous spans per
/// stream (a fixed limit, not configurable) and kills the connection with "too many gaps in stream
/// buffer" beyond that. A wider window lets more out-of-order data pile up after packet loss;
/// 8 and 16 MiB both dropped the connection on the same path where 4 MiB held.
#[cfg(feature = "iroh-net")]
fn transport_config() -> iroh::endpoint::QuicTransportConfig {
    use iroh::endpoint::{QuicTransportConfig, VarInt};

    const STREAM_WINDOW_MIB: u32 = 4;
    const CONNECTION_WINDOW_MIB: u32 = 16;

    QuicTransportConfig::builder()
        .stream_receive_window(VarInt::from_u32(STREAM_WINDOW_MIB * 1024 * 1024))
        .receive_window(VarInt::from_u32(CONNECTION_WINDOW_MIB * 1024 * 1024))
        .send_window((4 * STREAM_WINDOW_MIB as u64) * 1024 * 1024)
        .build()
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
            .transport_config(transport_config())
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

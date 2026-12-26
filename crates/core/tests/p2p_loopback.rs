//! End-to-end loopback integration tests exercising real `iroh 1.7` QUIC nodes:
//! 6-digit SAS pairing -> SQLite trust persistence -> 1v1 chat + ACK ->
//! multi-chunk file transfer with BLAKE3 verification, offer-before-hash streaming
//! (digest in the stream trailer), resume, and mixed-version wire compatibility.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use iroh::{
    endpoint::{presets, Connection, RelayMode},
    Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr,
};
use lan_im_core::network::{
    read_ctrl_frame, read_file_header, read_file_trailer, write_ctrl_frame, write_file_header,
    write_file_trailer,
};
use lan_im_core::transfer::part_file_path;
use lan_im_core::{
    next_event, AckStatus, AppConfig, CoreEngine, CoreEvent, TransferStatus, TrustState,
};
use lan_im_proto::{
    ControlFrame, DeviceOs, FileOfferItem, FileStreamHeader, FileStreamTrailer, ALPN_CTRL,
    ALPN_FILE, PROTO_VERSION,
};
use tokio::io::AsyncReadExt;
use tokio::sync::broadcast;
use tokio::time::timeout;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_iroh_pair_chat_and_file_transfer_loopback() {
    let base = std::env::temp_dir().join(format!("pinedrop-e2e-{}", Uuid::new_v4()));
    let alice_data = base.join("alice-data");
    let alice_dl = base.join("alice-dl");
    let bob_data = base.join("bob-data");
    let bob_dl = base.join("bob-dl");

    let alice_cfg = AppConfig {
        nickname: "Alice-Win".into(),
        download_dir: alice_dl.clone(),
        auto_accept_from_trusted: false,
        ..Default::default()
    };
    let bob_cfg = AppConfig {
        nickname: "Bob-Mac".into(),
        download_dir: bob_dl.clone(),
        auto_accept_from_trusted: false,
        ..Default::default()
    };

    let alice = CoreEngine::init_with_options(alice_cfg, alice_data, false)
        .await
        .expect("alice init");
    let bob = CoreEngine::init_with_options(bob_cfg, bob_data, false)
        .await
        .expect("bob init");

    let alice_id = alice.get_profile().await.endpoint_id;
    let bob_id = bob.get_profile().await.endpoint_id;

    let alice_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), alice.quic_port());
    let bob_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), bob.quic_port());

    alice
        .register_peer_addr(bob_id.clone(), bob_addr, "Bob-Mac".into())
        .await;
    bob.register_peer_addr(alice_id.clone(), alice_addr, "Alice-Win".into())
        .await;

    let mut alice_rx = alice.subscribe();
    let mut bob_rx = bob.subscribe();

    // 1. Pairing handshake with matching 6-digit SAS code.
    let alice_challenge = alice.request_pair(&bob_id).await.expect("request_pair");
    let bob_challenge = timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::PairRequested(ch)) = bob_rx.recv().await {
                return ch;
            }
        }
    })
    .await
    .expect("bob should receive pair request");
    assert_eq!(alice_challenge.sas_code, bob_challenge.sas_code);

    bob.respond_pair(&alice_id, true)
        .await
        .expect("bob accept pair");

    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::PairUpdated {
                endpoint_id,
                trust_state,
            }) = alice_rx.recv().await
            {
                if endpoint_id == bob_id && trust_state == TrustState::Trusted {
                    return;
                }
            }
        }
    })
    .await
    .expect("alice should receive PairAccept");

    // 2. Real 1v1 encrypted chat message + Delivered ACK.
    let sent = alice
        .send_text(&bob_id, "你好 PineDrop 局域网直连!".into())
        .await
        .expect("send_text");
    assert_eq!(sent.status, AckStatus::Delivered);

    let received_msg = timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::MessageReceived(msg)) = bob_rx.recv().await {
                return msg;
            }
        }
    })
    .await
    .expect("bob should receive chat message");
    assert_eq!(received_msg.text, "你好 PineDrop 局域网直连!");

    // 3. Multi-chunk (2.5 MiB) file transfer with BLAKE3 verification.
    let src_file = base.join("sample-payload.bin");
    let payload: Vec<u8> = (0..(2 * 1024 * 1024 + 512 * 1024))
        .map(|i| (i % 251) as u8)
        .collect();
    tokio::fs::write(&src_file, &payload).await.unwrap();

    let offer = alice
        .send_files(&bob_id, vec![src_file])
        .await
        .expect("send_files");

    let offered_task_id = timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::TransferOffered { task_id, .. }) = bob_rx.recv().await {
                return task_id;
            }
        }
    })
    .await
    .expect("bob should receive TransferOffered");
    assert_eq!(offered_task_id, offer.task_id);

    bob.accept_transfer(&offered_task_id)
        .await
        .expect("bob accept_transfer");

    timeout(Duration::from_secs(15), async {
        loop {
            if let Ok(CoreEvent::TransferProgress(p)) = bob_rx.recv().await {
                if p.task_id == offered_task_id && p.status == TransferStatus::Completed {
                    return;
                }
            }
        }
    })
    .await
    .expect("bob should complete transfer with valid BLAKE3");

    let saved_file = bob_dl.join("sample-payload.bin");
    let received_bytes = tokio::fs::read(&saved_file).await.expect("read saved file");
    assert_eq!(received_bytes.len(), payload.len());
    assert_eq!(received_bytes, payload);

    // 4. Verify transfer history persistence in SQLite for both peers.
    let bob_transfers = bob
        .list_transfers(Some(&alice_id), 20, false)
        .await
        .expect("bob list_transfers");
    assert!(
        bob_transfers.iter().any(|tr| {
            tr.task_id == offered_task_id
                && tr.status == TransferStatus::Completed
                && tr.saved_path.is_some()
        }),
        "expected completed transfer {offered_task_id}, got: {bob_transfers:?}"
    );
    // 4b. Clearing a finished transfer from the queue survives in SQLite: the queue no longer
    // lists it, while chat attachment lookups (include_cleared) still find the record.
    let cleared = bob
        .clear_transfers_from_queue(std::slice::from_ref(&offered_task_id))
        .await
        .expect("bob clear_transfers_from_queue");
    assert_eq!(cleared, 1);
    assert!(!bob
        .list_transfers(Some(&alice_id), 20, false)
        .await
        .expect("bob list_transfers")
        .iter()
        .any(|tr| tr.task_id == offered_task_id));
    assert!(bob
        .list_transfers(Some(&alice_id), 20, true)
        .await
        .expect("bob list_transfers including cleared")
        .iter()
        .any(|tr| tr.task_id == offered_task_id && tr.saved_path.is_some()));

    let alice_transfers = alice
        .list_transfers(Some(&bob_id), 20, false)
        .await
        .expect("alice list_transfers");
    assert!(alice_transfers
        .iter()
        .any(|tr| tr.task_id == offered_task_id && tr.direction == "send"));

    // 5. Quoted reply roundtrip.
    let reply = bob
        .send_text_with_reply(&alice_id, "收到文件啦".into(), Some(sent.msg_id.clone()))
        .await
        .expect("send_text_with_reply");
    assert_eq!(reply.reply_to.as_deref(), Some(sent.msg_id.as_str()));
    let alice_reply = timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::MessageReceived(msg)) = alice_rx.recv().await {
                if msg.msg_id == reply.msg_id {
                    return msg;
                }
            }
        }
    })
    .await
    .expect("alice should receive reply message");
    assert_eq!(alice_reply.reply_to.as_deref(), Some(sent.msg_id.as_str()));

    // 6. Window shake / nudge roundtrip + cooldown protection.
    alice.send_nudge(&bob_id).await.expect("send_nudge");
    let nudged_peer = timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::NudgeReceived { peer_id, .. }) = bob_rx.recv().await {
                return peer_id;
            }
        }
    })
    .await
    .expect("bob should receive nudge");
    assert_eq!(nudged_peer, alice_id);
    assert!(
        alice.send_nudge(&bob_id).await.is_err(),
        "immediate second nudge should be rate-limited"
    );

    // 7. Presence update propagation (Busy with status text -> Invisible).
    alice
        .update_presence(lan_im_core::UserPresence::Busy, "专注开发中".into())
        .await;
    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::PeerUpdated(peer)) = bob_rx.recv().await {
                if peer.endpoint_id == alice_id
                    && peer.presence == lan_im_core::UserPresence::Busy
                    && peer.status_text == "专注开发中"
                {
                    return;
                }
            }
        }
    })
    .await
    .expect("bob should receive alice busy presence update");

    alice
        .update_presence(lan_im_core::UserPresence::Invisible, String::new())
        .await;
    timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(CoreEvent::PeerOffline { endpoint_id }) = bob_rx.recv().await {
                if endpoint_id == alice_id {
                    return;
                }
            }
        }
    })
    .await
    .expect("bob should see alice go offline when invisible");

    alice.shutdown().await;
    bob.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&base).await;
}

// ---------------------------------------------------------------------------
// Offer-before-hash streaming, resume, and mixed-version wire compatibility.
// ---------------------------------------------------------------------------

/// One MiB over the sender's pre-offer hashing budget: such files must be offered before they
/// are hashed, with the digest arriving as the stream trailer instead.
const BIG_FILE_BYTES: usize = 33 * 1024 * 1024;

type Shared<T> = Arc<Mutex<T>>;

fn patterned(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

/// Wait for the next engine event `matches` accepts, skipping everything else.
async fn wait_event(
    rx: &mut broadcast::Receiver<CoreEvent>,
    what: &str,
    mut matches: impl FnMut(&CoreEvent) -> bool,
) -> CoreEvent {
    timeout(Duration::from_secs(30), async {
        while let Some(event) = next_event(rx).await {
            if matches(&event) {
                return event;
            }
        }
        panic!("event channel closed while waiting for {what}")
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
}

async fn wait_offered_task(rx: &mut broadcast::Receiver<CoreEvent>) -> String {
    match wait_event(rx, "TransferOffered", |event| {
        matches!(event, CoreEvent::TransferOffered { .. })
    })
    .await
    {
        CoreEvent::TransferOffered { task_id, .. } => task_id,
        _ => unreachable!(),
    }
}

async fn wait_status(
    rx: &mut broadcast::Receiver<CoreEvent>,
    task_id: &str,
    status: TransferStatus,
) {
    wait_event(rx, "transfer status", |event| {
        matches!(event, CoreEvent::TransferProgress(p) if p.task_id == task_id && p.status == status)
    })
    .await;
}

async fn spawn_engine(base: &Path, tag: &str) -> Result<(CoreEngine, String, SocketAddr)> {
    let cfg = AppConfig {
        nickname: tag.to_string(),
        download_dir: base.join(format!("{tag}-dl")),
        ..Default::default()
    };
    let engine =
        CoreEngine::init_with_options(cfg, base.join(format!("{tag}-data")), false).await?;
    let id = engine.get_profile().await.endpoint_id;
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), engine.quic_port());
    Ok((engine, id, addr))
}

/// What the scripted peer read from one `ALPN_FILE` stream.
struct ReceivedStream {
    data: Vec<u8>,
    trailer: Option<FileStreamTrailer>,
}

/// Minimal protocol-speaking peer on a bare `iroh` endpoint. It shows a test exactly what the
/// real engine puts on the wire, and can play an up-to-date peer, an outdated one, or a peer
/// built before `Hello` existed (which never answers it). It also doubles as a hostile sender.
struct ScriptedPeer {
    endpoint: Endpoint,
    endpoint_id: String,
    addr: SocketAddr,
    offers: Shared<Vec<(String, Vec<FileOfferItem>)>>,
    streams: Shared<Vec<(String, ReceivedStream)>>,
    errors: Shared<Vec<String>>,
    server: tokio::task::JoinHandle<()>,
}

impl ScriptedPeer {
    /// `hello_version`: `Some(v)` answers `Hello` as a peer speaking version `v`, `None` ignores it.
    async fn bind(hello_version: Option<u32>) -> Result<Self> {
        let endpoint = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::generate())
            .relay_mode(RelayMode::Disabled)
            .alpns(vec![ALPN_CTRL.to_vec(), ALPN_FILE.to_vec()])
            .bind()
            .await?;
        let endpoint_id = endpoint.id().to_string();
        let addr = SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            endpoint
                .bound_sockets()
                .into_iter()
                .find(|s| s.is_ipv4())
                .map(|s| s.port())
                .unwrap(),
        );
        let (offers, streams, errors) = (Shared::default(), Shared::default(), Shared::default());
        let server = tokio::spawn(serve_scripted(
            endpoint.clone(),
            endpoint_id.clone(),
            hello_version,
            offers.clone(),
            streams.clone(),
            errors.clone(),
        ));
        Ok(Self {
            endpoint,
            endpoint_id,
            addr,
            offers,
            streams,
            errors,
            server,
        })
    }

    async fn connect_to(&self, id: &str, addr: SocketAddr, alpn: &[u8]) -> Result<Connection> {
        let addr = EndpointAddr::from_parts(EndpointId::from_str(id)?, [TransportAddr::Ip(addr)]);
        Ok(self.endpoint.connect(addr, alpn).await?)
    }

    /// Send one control frame to the engine.
    async fn send_frame(&self, id: &str, addr: SocketAddr, frame: &ControlFrame) -> Result<()> {
        let conn = self.connect_to(id, addr, ALPN_CTRL).await?;
        let (mut send, _recv) = conn.open_bi().await?;
        write_ctrl_frame(&mut send, frame).await?;
        send.finish()?;
        // Same grace period the engine uses, so the frame is drained before CONNECTION_CLOSE.
        tokio::time::sleep(Duration::from_millis(150)).await;
        conn.close(0u32.into(), b"done");
        Ok(())
    }

    /// Push a file stream for `task_id` to the engine, announcing `announced_len` bytes but
    /// sending only `data`, optionally followed by a trailer.
    async fn send_stream(
        &self,
        id: &str,
        addr: SocketAddr,
        task_id: &str,
        data: &[u8],
        announced_len: u64,
        trailer: Option<&FileStreamTrailer>,
    ) -> Result<()> {
        let conn = self.connect_to(id, addr, ALPN_FILE).await?;
        let (mut send, mut recv) = conn.open_bi().await?;
        write_file_header(
            &mut send,
            &FileStreamHeader {
                task_id: task_id.to_string(),
                file_index: 0,
                offset: 0,
                length: announced_len,
            },
        )
        .await?;
        send.write_all(data).await?;
        if let Some(trailer) = trailer {
            write_file_trailer(&mut send, trailer).await?;
        }
        send.finish()?;
        // The engine only replies once it has processed the stream (or given up on it).
        let _ = timeout(
            Duration::from_secs(5),
            AsyncReadExt::read_to_end(&mut recv, &mut Vec::new()),
        )
        .await;
        conn.close(0u32.into(), b"done");
        Ok(())
    }

    async fn wait_offer(&self, task_id: &str) -> Vec<FileOfferItem> {
        timeout(Duration::from_secs(10), async {
            loop {
                let found = self
                    .offers
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(id, _)| id == task_id)
                    .map(|(_, items)| items.clone());
                if let Some(items) = found {
                    return items;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("scripted peer should receive the offer")
    }

    async fn wait_stream(&self, task_id: &str) -> ReceivedStream {
        timeout(Duration::from_secs(10), async {
            loop {
                let idx = self
                    .streams
                    .lock()
                    .unwrap()
                    .iter()
                    .position(|(id, _)| id == task_id);
                if let Some(idx) = idx {
                    return self.streams.lock().unwrap().remove(idx).1;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("scripted peer should receive the file stream")
    }

    /// Stop the peer and make sure nothing went wrong on its side of the wire.
    async fn finish(self) {
        self.endpoint.close().await;
        self.server
            .await
            .expect("scripted peer server task panicked");
        let errors = self.errors.lock().unwrap().clone();
        assert!(errors.is_empty(), "scripted peer errors: {errors:?}");
    }
}

async fn serve_scripted(
    endpoint: Endpoint,
    endpoint_id: String,
    hello_version: Option<u32>,
    offers: Shared<Vec<(String, Vec<FileOfferItem>)>>,
    streams: Shared<Vec<(String, ReceivedStream)>>,
    errors: Shared<Vec<String>>,
) {
    while let Some(incoming) = endpoint.accept().await {
        let conn = match incoming.await {
            Ok(conn) => conn,
            Err(err) => {
                errors.lock().unwrap().push(format!("accept: {err}"));
                continue;
            }
        };
        let (offers, streams, errors) = (offers.clone(), streams.clone(), errors.clone());
        let endpoint_id = endpoint_id.clone();
        tokio::spawn(async move {
            let handled: Result<()> = async {
                let alpn = conn.alpn().to_vec();
                let (mut send, mut recv) = conn.accept_bi().await?;
                if alpn == ALPN_CTRL {
                    let frame = read_ctrl_frame(&mut recv).await?;
                    let reply = match frame {
                        ControlFrame::Hello { .. } => {
                            hello_version.map(|proto_version| ControlFrame::Hello {
                                endpoint_id,
                                nickname: "scripted".into(),
                                os: DeviceOs::Windows,
                                ts_ms: 0,
                                proto_version,
                            })
                        }
                        ControlFrame::FileOffer { task_id, items, .. } => {
                            offers.lock().unwrap().push((task_id, items));
                            None
                        }
                        _ => None,
                    };
                    if let Some(reply) = reply {
                        write_ctrl_frame(&mut send, &reply).await?;
                    }
                    send.finish()?;
                } else if alpn == ALPN_FILE {
                    let header = read_file_header(&mut recv).await?;
                    let mut data = vec![0u8; header.length as usize];
                    recv.read_exact(&mut data).await?;
                    let trailer = read_file_trailer(&mut recv).await?;
                    streams
                        .lock()
                        .unwrap()
                        .push((header.task_id, ReceivedStream { data, trailer }));
                    send.write_all(b"OK").await?;
                    send.finish()?;
                }
                Ok(())
            }
            .await;
            if let Err(err) = handled {
                errors.lock().unwrap().push(err.to_string());
            }
            let _ = timeout(Duration::from_secs(3), conn.closed()).await;
        });
    }
}

async fn accept_offer(
    peer: &ScriptedPeer,
    id: &str,
    addr: SocketAddr,
    task_id: &str,
) -> Result<()> {
    peer.send_frame(
        id,
        addr,
        &ControlFrame::FileAccept {
            task_id: task_id.to_string(),
            resume_offsets: vec![0],
        },
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn large_file_is_offered_before_hashing_and_verified_by_stream_trailer() -> Result<()> {
    let base = std::env::temp_dir().join(format!("pinedrop-big-{}", Uuid::new_v4()));
    let (alice, alice_id, alice_addr) = spawn_engine(&base, "alice").await?;
    let (bob, bob_id, bob_addr) = spawn_engine(&base, "bob").await?;
    alice
        .register_peer_addr(bob_id.clone(), bob_addr, "Bob".into())
        .await;
    bob.register_peer_addr(alice_id.clone(), alice_addr, "Alice".into())
        .await;
    let mut alice_rx = alice.subscribe();
    let mut bob_rx = bob.subscribe();
    let bob_dl = base.join("bob-dl");
    let data = patterned(BIG_FILE_BYTES);

    // 1. Fresh transfer of a file too big to hash up front.
    let big = base.join("big.bin");
    tokio::fs::write(&big, &data).await?;
    let offer = alice.send_files(&bob_id, vec![big]).await?;
    let task = wait_offered_task(&mut bob_rx).await;
    assert_eq!(task, offer.task_id);
    bob.accept_transfer(&task).await?;
    wait_status(&mut bob_rx, &task, TransferStatus::Completed).await;
    wait_status(&mut alice_rx, &task, TransferStatus::Completed).await;
    assert_eq!(tokio::fs::read(bob_dl.join("big.bin")).await?, data);

    // 2. Resume with half the file already on disk: only the rest crosses the wire, yet the
    //    trailer must still cover the whole file.
    let resumed = base.join("resumed.bin");
    tokio::fs::write(&resumed, &data).await?;
    let resume_at = BIG_FILE_BYTES / 2;
    tokio::fs::write(bob_dl.join("resumed.bin.part"), &data[..resume_at]).await?;
    let offer = alice.send_files(&bob_id, vec![resumed]).await?;
    let task = wait_offered_task(&mut bob_rx).await;
    assert_eq!(task, offer.task_id);
    bob.accept_transfer(&task).await?;
    wait_status(&mut bob_rx, &task, TransferStatus::Completed).await;
    assert_eq!(tokio::fs::read(bob_dl.join("resumed.bin")).await?, data);
    assert!(!bob_dl.join("resumed.bin.part").exists());

    alice.shutdown().await;
    bob.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&base).await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sender_adapts_the_wire_to_the_peer_protocol_version() -> Result<()> {
    let base = std::env::temp_dir().join(format!("pinedrop-compat-{}", Uuid::new_v4()));
    let (alice, alice_id, alice_addr) = spawn_engine(&base, "alice").await?;
    let mut alice_rx = alice.subscribe();
    let data = patterned(BIG_FILE_BYTES);
    let small_data = b"small enough to hash up front".to_vec();
    let big = base.join("big.bin");
    let small = base.join("small.txt");
    tokio::fs::write(&big, &data).await?;
    tokio::fs::write(&small, &small_data).await?;
    let big_digest = *blake3::hash(&data).as_bytes();

    // Up-to-date peer: a file past the budget is offered before it is hashed, and the digest
    // follows the bytes as the stream trailer.
    let modern = ScriptedPeer::bind(Some(PROTO_VERSION)).await?;
    alice
        .register_peer_addr(modern.endpoint_id.clone(), modern.addr, "modern".into())
        .await;
    let offer = alice
        .send_files(&modern.endpoint_id, vec![big.clone()])
        .await?;
    let items = modern.wait_offer(&offer.task_id).await;
    assert!(
        items[0].blake3.is_none(),
        "oversized file must be offered before hashing"
    );
    accept_offer(&modern, &alice_id, alice_addr, &offer.task_id).await?;
    let stream = modern.wait_stream(&offer.task_id).await;
    assert_eq!(stream.data, data);
    assert_eq!(stream.trailer.map(|t| t.blake3), Some(big_digest));
    wait_status(&mut alice_rx, &offer.task_id, TransferStatus::Completed).await;

    // ...while a small file keeps its digest inside the offer and is sent without a trailer,
    // exactly as before.
    let offer = alice
        .send_files(&modern.endpoint_id, vec![small.clone()])
        .await?;
    let items = modern.wait_offer(&offer.task_id).await;
    assert_eq!(items[0].blake3, Some(*blake3::hash(&small_data).as_bytes()));
    accept_offer(&modern, &alice_id, alice_addr, &offer.task_id).await?;
    let stream = modern.wait_stream(&offer.task_id).await;
    assert_eq!(stream.data, small_data);
    assert!(
        stream.trailer.is_none(),
        "digest already travelled in the offer"
    );

    // Outdated peers cannot read a trailer, so every digest must sit inside the offer, whether
    // they answer `Hello` with an older version or (built before `Hello`) not at all.
    let outdated_peers = [
        ScriptedPeer::bind(Some(PROTO_VERSION - 1)).await?,
        ScriptedPeer::bind(None).await?,
    ];
    for outdated in outdated_peers {
        alice
            .register_peer_addr(
                outdated.endpoint_id.clone(),
                outdated.addr,
                "outdated".into(),
            )
            .await;
        let offer = alice
            .send_files(&outdated.endpoint_id, vec![big.clone()])
            .await?;
        let items = outdated.wait_offer(&offer.task_id).await;
        assert_eq!(items[0].blake3, Some(big_digest));
        accept_offer(&outdated, &alice_id, alice_addr, &offer.task_id).await?;
        let stream = outdated.wait_stream(&offer.task_id).await;
        assert_eq!(stream.data, data);
        assert!(
            stream.trailer.is_none(),
            "outdated peers must not receive a trailer"
        );
        outdated.finish().await;
    }
    modern.finish().await;

    alice.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&base).await;
    Ok(())
}

/// One hostile file transfer towards the engine under test.
struct HostileTransfer<'a> {
    /// File name announced in the offer.
    name: &'a str,
    /// Size announced in the offer and the stream header.
    announced_len: u64,
    /// Bytes actually sent.
    data: &'a [u8],
    /// Trailer appended after the bytes, if any.
    trailer: Option<&'a FileStreamTrailer>,
}

/// Offer `transfer` to `bob` as `sender` without a digest, have the engine accept it, then
/// push the bytes. Waits until the engine reports the task as failed.
async fn hostile_transfer(
    sender: &ScriptedPeer,
    bob: &CoreEngine,
    bob_id: &str,
    bob_addr: SocketAddr,
    bob_rx: &mut broadcast::Receiver<CoreEvent>,
    transfer: HostileTransfer<'_>,
) {
    let HostileTransfer {
        name,
        announced_len,
        data,
        trailer,
    } = transfer;
    let task_id = Uuid::new_v4().to_string();
    sender
        .send_frame(
            bob_id,
            bob_addr,
            &ControlFrame::FileOffer {
                task_id: task_id.clone(),
                items: vec![FileOfferItem {
                    rel_path: name.into(),
                    size: announced_len,
                    blake3: None,
                }],
                total_bytes: announced_len,
                ts_ms: 0,
            },
        )
        .await
        .unwrap();
    assert_eq!(wait_offered_task(bob_rx).await, task_id);
    bob.accept_transfer(&task_id).await.unwrap();
    sender
        .send_stream(bob_id, bob_addr, &task_id, data, announced_len, trailer)
        .await
        .unwrap();
    wait_status(bob_rx, &task_id, TransferStatus::Failed).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn receiver_fails_tampered_or_truncated_streams_without_finalizing() -> Result<()> {
    let base = std::env::temp_dir().join(format!("pinedrop-hostile-{}", Uuid::new_v4()));
    let (bob, bob_id, bob_addr) = spawn_engine(&base, "bob").await?;
    let mut bob_rx = bob.subscribe();
    let mallory = ScriptedPeer::bind(Some(PROTO_VERSION)).await?;
    bob.register_peer_addr(mallory.endpoint_id.clone(), mallory.addr, "mallory".into())
        .await;
    let bob_dl = base.join("bob-dl");
    let payload = b"payload whose digest will not match".to_vec();
    let size = payload.len() as u64;

    // 1. Trailer digest that does not match the bytes.
    hostile_transfer(
        &mallory,
        &bob,
        &bob_id,
        bob_addr,
        &mut bob_rx,
        HostileTransfer {
            name: "tampered.bin",
            announced_len: size,
            data: &payload,
            trailer: Some(&FileStreamTrailer { blake3: [0u8; 32] }),
        },
    )
    .await;
    assert!(
        !bob_dl.join("tampered.bin").exists(),
        "a file that failed BLAKE3 verification must not be finalized"
    );

    // 2. Stream that ends before all announced bytes arrived, with no digest to catch it.
    hostile_transfer(
        &mallory,
        &bob,
        &bob_id,
        bob_addr,
        &mut bob_rx,
        HostileTransfer {
            name: "truncated.bin",
            announced_len: size * 4,
            data: &payload,
            trailer: None,
        },
    )
    .await;
    let truncated = bob_dl.join("truncated.bin");
    assert!(
        !truncated.exists(),
        "a stream that ended early must not be finalized"
    );
    // The partial download is kept so a retry can resume from it.
    assert_eq!(tokio::fs::read(part_file_path(&truncated)).await?, payload);

    mallory.finish().await;
    bob.shutdown().await;
    let _ = tokio::fs::remove_dir_all(&base).await;
    Ok(())
}

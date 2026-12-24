//! End-to-end loopback integration test exercising two real `iroh 1.7` QUIC nodes:
//! 6-digit SAS pairing -> SQLite trust persistence -> 1v1 chat + ACK ->
//! multi-chunk file transfer with BLAKE3 verification.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use lan_im_core::{AckStatus, AppConfig, CoreEngine, CoreEvent, TransferStatus, TrustState};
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
        .list_transfers(Some(&alice_id), 20)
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
    let alice_transfers = alice
        .list_transfers(Some(&bob_id), 20)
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

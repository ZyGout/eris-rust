//! The shard manager: identify buckets, the connection queue and the relayed shard events.

use std::time::Duration;

use serde_json::json;

use crate::client::{Client, ClientOptions};
use crate::events::Event;
use crate::gateway::test_support::*;
use crate::gateway::{Shard, ShardManagerOptions};
use crate::util::latency::now_ms;

fn client() -> Client {
    Client::new("Bot t", ClientOptions::default()).unwrap()
}

// parity: ShardManager.constructor:concurrency-default, ShardManager.constructor:state, ShardManager.setConcurrency:set, ShardManager.toString:format, ShardManager.toJSON:props
#[tokio::test]
async fn a_new_manager_is_empty() {
    let client = client();
    let shards = client.shards();
    assert_eq!(ShardManagerOptions::default().concurrency, 1);
    assert_eq!(shards.options().concurrency, 1);
    assert!(shards.buckets().is_empty() && shards.connect_queue().is_empty() && !shards.connect_timeout());
    shards.set_concurrency(16);
    assert_eq!(shards.options().concurrency, 16);
    assert_eq!(shards.to_string(), "[ShardManager 0]");
    assert_eq!(
        shards.to_json(),
        json!({ "buckets": [], "connectQueue": [], "connectTimeout": null, "options": { "concurrency": 16 } })
    );
    // Buckets keep the order they were first used in (Eris's Map), not their key order.
    shards.set_concurrency(2);
    shards.ready_packet(1);
    shards.ready_packet(0);
    assert_eq!(shards.buckets().keys().copied().collect::<Vec<_>>(), vec![1, 0]);
    let at = shards.buckets();
    assert_eq!(shards.to_json()["buckets"], json!([at[&1], at[&0]]));
}

// parity: ShardManager.tryConnect:empty, ShardManager.tryConnect:bucket-key, ShardManager.tryConnect:bucket-wait, ShardManager.tryConnect:retry-timer, ShardManager.tryConnect:bucket-busy, ShardManager.tryConnect:eris-skip-bug, ShardManager._readyPacketCB:bucket, ShardManager._readyPacketCB:retry
#[tokio::test]
async fn shards_wait_for_their_identify_bucket() {
    let gateway = MockGateway::start().await;
    let client = client();
    client.state().gateway_url = Some(gateway.url());
    let shards = client.shards();
    shards.set_concurrency(2);
    shards.try_connect();
    assert!(!shards.connect_timeout(), "an empty queue does nothing");
    // Shards 0 and 2 share bucket 0, shard 1 is in bucket 1; bucket 0 connected just now.
    for id in 0..3 {
        shards.add(Shard::new(id, &client), false);
    }
    let bucket0_connected = now_ms();
    shards.ready_packet(0);
    assert!(shards.buckets()[&0] >= bucket0_connected);
    for id in [0, 1, 2] {
        shards.connect((*shards.get(&id).unwrap()).clone());
    }
    // Shard 1 connects at once (Eris would skip the shard after a connected one).
    let _socket = gateway.accept().await;
    assert_eq!(shards.connect_queue(), vec![0, 2]);
    assert!(shards.get(&1).unwrap().connecting());
    assert!(shards.connect_timeout(), "the rest is retried");
    // A shard with a session skips the 5 second wait, but not a connecting shard of its bucket.
    let s2 = shards.get(&2).unwrap();
    s2.inner.set_session(Some("s".into()));
    shards.try_connect();
    let _socket = gateway.accept().await;
    assert_eq!(shards.connect_queue(), vec![0]);
    let s0 = shards.get(&0).unwrap();
    s0.inner.set_session(Some("s".into()));
    shards.try_connect();
    assert_eq!(shards.connect_queue(), vec![0], "shard 2 of bucket 0 is connecting");
    // The retry timer tries again every 500 ms.
    s2.inner.connecting.store(false, std::sync::atomic::Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(shards.connect_queue().is_empty());
    let _socket = gateway.accept().await;
}

// parity: ShardManager.spawn:existing
#[tokio::test]
async fn spawning_again_reuses_the_shard() {
    let client = client();
    client.shards().add(Shard::new(0, &client), false);
    let before = client.shards().get(&0).unwrap();
    before.inner.set_status(crate::gateway::ShardStatus::Ready);
    client.shards().spawn(0).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &before.inner,
        &client.shards().get(&0).unwrap().inner
    ));
    assert!(
        client.shards().connect_queue().is_empty(),
        "not disconnected, not queued"
    );
}

#[tokio::test]
async fn the_client_is_ready_when_every_shard_is() {
    let client = client();
    let mut events = client.subscribe();
    for id in 0..2 {
        client.shards().add(Shard::new(id, &client), false);
    }
    let s0 = client.shards().get(&0).unwrap();
    let s1 = client.shards().get(&1).unwrap();
    s0.check_ready().unwrap();
    assert!(!client.ready(), "shard 1 is not ready");
    s1.inner.ready.store(true, std::sync::atomic::Ordering::SeqCst);
    s1.inner.run(|c| c.shard_resume());
    assert!(client.ready());
    assert!(client.start_time() > 0);
    let all = drain(&mut events);
    let names: Vec<&str> = all
        .iter()
        .filter_map(|e| match **e {
            Event::ShardReady { .. } => Some("shardReady"),
            Event::ShardResume { .. } => Some("shardResume"),
            Event::Ready => Some("ready"),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["shardReady", "shardResume", "ready"]);
    // One shard down: still ready; both down: disconnect.
    let _sent = attach(&s0);
    s0.disconnect(Default::default(), None).unwrap();
    assert!(client.ready());
    let _sent = attach(&s1);
    s1.disconnect(Default::default(), None).unwrap();
    assert!(!client.ready());
    assert_eq!(client.start_time(), 0);
    assert!(drain(&mut events).iter().any(|e| matches!(**e, Event::Disconnect)));
}

#[test]
fn two_shards_turning_ready_together_emit_ready_once() {
    // Eris's single thread runs each listener to completion; here two shards may finish at the
    // same moment on two threads, and the client must still turn ready once.
    for _ in 0..200 {
        let client = client();
        let mut events = client.subscribe();
        for id in 0..2 {
            let shard = Shard::new(id, &client);
            shard.inner.ready.store(true, std::sync::atomic::Ordering::SeqCst);
            client.shards().add(shard, false);
        }
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let threads: Vec<_> = (0..2)
            .map(|id| {
                let (client, barrier) = (client.clone(), std::sync::Arc::clone(&barrier));
                std::thread::spawn(move || {
                    barrier.wait();
                    client.shards().on_shard_ready(&client, id);
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let readies = drain(&mut events)
            .iter()
            .filter(|e| matches!(***e, Event::Ready))
            .count();
        assert_eq!(readies, 1);
    }
}

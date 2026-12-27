//! Launchers in a call over loopback: one's voice reaches the
//! others through real iroh connections (two, or a group of three), a
//! stranger's key is turned away,
//! and what friends.lapi.sh says about a call is read with care.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey};
use serde_json::json;

use super::call::{key_text, peers_of, seated, seated_with};
use super::capture::{Activation, Shaping};
use super::codec::FRAME;
use super::codec::tests::voice;
use super::engine::Engine;
use super::frame::ALPN;
use super::net::{AddrOf, Mesh, Sink};
use crate::sync::lock;
use crate::tunnel::endpoint::{Reach, bind_for};

async fn endpoint() -> Endpoint {
    bind_for(Reach::Loopback, Some(ALPN), SecretKey::generate())
        .await
        .unwrap()
}

fn engine() -> Arc<Mutex<Engine>> {
    Arc::new(Mutex::new(Engine::new(Shaping {
        activation: Activation::Always,
        noise_suppression: false,
        ..Shaping::default()
    })))
}

fn sink(engine: &Arc<Mutex<Engine>>) -> Sink {
    let engine = Arc::clone(engine);
    Arc::new(move |id, wire| lock(&engine).receive(id, wire))
}

fn book(addrs: Vec<EndpointAddr>) -> AddrOf {
    let addrs: HashMap<EndpointId, EndpointAddr> = addrs.into_iter().map(|a| (a.id, a)).collect();
    Arc::new(move |key| {
        addrs
            .get(&key)
            .cloned()
            .unwrap_or_else(|| EndpointAddr::new(key))
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_voice_crosses_from_one_launcher_to_the_other_and_strangers_stay_out() {
    let (a_end, b_end, stranger) = (endpoint().await, endpoint().await, endpoint().await);
    let (a_id, b_id) = (a_end.id(), b_end.id());
    let addrs = book(vec![a_end.addr(), b_end.addr()]);
    let (a, b) = (engine(), engine());
    lock(&a).set_peers(&["b".into()]);
    lock(&b).set_peers(&["a".into()]);
    let a_mesh = Mesh::start(a_end, Arc::clone(&addrs), sink(&a));
    let b_mesh = Mesh::start(b_end, Arc::clone(&addrs), sink(&b));
    a_mesh.set_peers(HashMap::from([(b_id, "b".to_owned())]));
    b_mesh.set_peers(HashMap::from([(a_id, "a".to_owned())]));

    // Someone with B's address but no seat in the call.
    let intruder = stranger.connect(addrs(b_id), ALPN).await;
    if let Ok(connection) = intruder {
        let _ = connection.send_datagram(vec![1, 1, 0, 0, 9].into());
        let closed = tokio::time::timeout(Duration::from_secs(5), connection.closed()).await;
        assert!(closed.is_ok(), "turned away");
    }

    let (a_send, mut heard) = (a_mesh.sender(), Vec::new());
    let sound = voice(FRAME * 150);
    let mut connected = false;
    for chunk in sound.chunks(FRAME) {
        let frames = lock(&a).capture(chunk);
        for frame in frames {
            a_send.send(frame.encode());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        heard.extend(lock(&b).play());
        connected |= !b_mesh.sender().paths().is_empty();
    }
    assert!(connected, "B sees how A is reached");
    let loud = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32;
    let tail = &heard[heard.len() - FRAME * 50..];
    assert!(
        loud(tail) > loud(&sound) * 0.2,
        "{} against {}",
        loud(tail),
        loud(&sound)
    );
    assert_eq!(lock(&b).sound().speakers, ["a"]);
    // What the live test counts: the link's packets and bytes each way.
    let link = b_mesh.sender().links()["a"];
    assert!(link.packets_in >= 100, "{link:?}");
    assert!(link.bytes_in > link.packets_in * 20, "{link:?}");

    // A leaves: B hangs up on A's key.
    b_mesh.set_peers(HashMap::new());
    assert!(b_mesh.sender().paths().is_empty());
    a_mesh.close().await;
    b_mesh.close().await;
    stranger.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn in_a_group_everyone_hears_the_two_others() {
    let ends = [endpoint().await, endpoint().await, endpoint().await];
    let ids: Vec<EndpointId> = ends.iter().map(Endpoint::id).collect();
    let names = ["a", "b", "c"];
    let addrs = book(ends.iter().map(Endpoint::addr).collect());
    let engines: Vec<_> = (0..3).map(|_| engine()).collect();
    let mut meshes = Vec::new();
    for (i, end) in ends.into_iter().enumerate() {
        let others: Vec<usize> = (0..3).filter(|j| *j != i).collect();
        let peer_names: Vec<String> = others.iter().map(|j| names[*j].to_owned()).collect();
        lock(&engines[i]).set_peers(&peer_names);
        let mesh = Mesh::start(end, Arc::clone(&addrs), sink(&engines[i]));
        mesh.set_peers(
            others
                .iter()
                .map(|j| (ids[*j], names[*j].to_owned()))
                .collect(),
        );
        meshes.push(mesh);
    }
    // A and B speak; C hears both, and each of them hears the other.
    let sound = voice(FRAME * 150);
    let senders: Vec<_> = meshes.iter().map(Mesh::sender).collect();
    let mut heard: Vec<Vec<f32>> = vec![Vec::new(); 3];
    let mut speakers: Vec<Vec<String>> = vec![Vec::new(); 3];
    for chunk in sound.chunks(FRAME) {
        for speaker in [0, 1] {
            let frames = lock(&engines[speaker]).capture(chunk);
            for frame in frames {
                senders[speaker].send(frame.encode());
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        for (i, engine) in engines.iter().enumerate() {
            heard[i].extend(lock(engine).play());
            let mut now = lock(engine).sound().speakers;
            now.sort();
            if now.len() > speakers[i].len() {
                speakers[i] = now;
            }
        }
    }
    assert_eq!(speakers[2], ["a", "b"], "C hears A and B");
    assert_eq!(speakers[0], ["b"]);
    assert_eq!(speakers[1], ["a"]);
    for mesh in meshes {
        mesh.close().await;
    }
}

#[test]
fn a_calls_view_is_read_with_care() {
    let key = |n: u8| SecretKey::from_bytes(&[n; 32]).public();
    let call = json!({
        "seats": [
            { "id": "me", "endpoint": key_text(key(1)) },
            { "id": "friend", "endpoint": key_text(key(2)) },
            // Blocked or not seated: no key.
            { "id": "blocker" },
            { "id": "upper", "endpoint": key_text(key(3)).to_uppercase() },
            { "id": "short", "endpoint": "abc" },
            { "id": "x".repeat(65), "endpoint": key_text(key(4)) },
        ]
    });
    let peers = peers_of(&call, "me");
    assert_eq!(peers, HashMap::from([(key(2), "friend".to_owned())]));
    assert!(seated(&call, "me"));
    assert!(!seated(&call, "someone"));
    // Only a view with this join's own endpoint counts as made after it.
    assert!(seated_with(&call, "me", &key_text(key(1))));
    assert!(!seated_with(&call, "me", &key_text(key(9))));
    assert!(!seated_with(&call, "someone", &key_text(key(1))));
    assert!(peers_of(&json!({ "seats": "all" }), "me").is_empty());
    assert!(peers_of(&json!(null), "me").is_empty());
}

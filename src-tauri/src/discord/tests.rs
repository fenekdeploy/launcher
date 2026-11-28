use super::*;

const ON: Shown = Shown {
    on: true,
    build_name: false,
    server: false,
};

fn game<'a>(server: Option<&'a str>, name: &'a str) -> Game<'a> {
    Game {
        version: "1.21.4",
        loader: Some("Fabric"),
        build_name: name,
        server,
        start: 1_800_000_000,
    }
}

#[test]
fn only_the_version_shows_by_default() {
    let activity = build(ON, &game(Some("mc.hypixel.net:25565"), "Моя сборка"), "ru").unwrap();
    assert_eq!(activity.details, "Minecraft 1.21.4 · Fabric");
    assert_eq!(activity.state, None, "build name and server stay hidden");
    assert_eq!(activity.start, 1_800_000_000);
    assert_eq!(activity.button_label, "Скачать лаунчер");
    assert_eq!(activity.button_url, "https://fenek.to/ru/");
    let text = activity.to_json().to_string();
    assert!(!text.contains("hypixel") && !text.contains("Моя"));
}

#[test]
fn turned_off_shows_nothing() {
    let off = Shown { on: false, ..ON };
    assert!(build(off, &game(None, "x"), "en").is_none());
}

#[test]
fn the_build_name_and_server_show_when_chosen() {
    let all = Shown {
        on: true,
        build_name: true,
        server: true,
    };
    let activity = build(all, &game(Some("Play.Example.org:25565"), "Sky"), "en").unwrap();
    assert_eq!(activity.state.as_deref(), Some("Sky · play.example.org"));
    let activity = build(all, &game(Some("play.example.org:25570"), "Sky"), "ar-EG").unwrap();
    assert_eq!(
        activity.state.as_deref(),
        Some("Sky · play.example.org:25570")
    );
    assert_eq!(activity.button_url, "https://fenek.to/ar/");
    let activity = build(all, &game(None, "Sky"), "pt-BR").unwrap();
    assert_eq!(activity.button_url, "https://fenek.to/pt-br/");
    let activity = build(all, &game(None, "Sky"), "pt").unwrap();
    assert_eq!(activity.button_url, "https://fenek.to/pt-br/");
    let activity = build(all, &game(None, "Sky"), "de").unwrap();
    assert!(!activity.button_label.is_empty());
    assert_eq!(activity.button_url, "https://fenek.to/");
    let activity = build(all, &game(None, "Sky"), "zz").unwrap();
    assert_eq!(activity.button_label, "Get the launcher");
    assert_eq!(activity.button_url, "https://fenek.to/");
}

#[test]
fn a_home_or_local_server_is_never_shown() {
    for address in [
        "127.0.0.1:25565",
        "192.168.1.20:25565",
        "10.0.0.5",
        "172.20.0.1:1234",
        "100.64.3.2",
        "169.254.1.1",
        "[::1]:25565",
        "[fd00::1]:25565",
        "[fe80::1]",
        "localhost:25565",
        "my-pc.local",
        "box.lan:25566",
        "",
        "not a host",
        "a:0",
    ] {
        assert_eq!(public_server(address), None, "{address}");
    }
    assert_eq!(public_server("1.2.3.4:25565").as_deref(), Some("1.2.3.4"));
    // A 26.4 code and parameters never reach Discord.
    let shown = public_server("s3cr3t@play.example.com:25570?room=r1").unwrap();
    assert!(
        !shown.contains("s3cr3t") && !shown.contains("r1"),
        "{shown}"
    );
    assert_eq!(public_server("s3cr3t@192.168.1.20:25565"), None);
}

#[test]
fn every_line_is_clean_and_bounded() {
    let all = Shown {
        on: true,
        build_name: true,
        server: false,
    };
    let long = "щ".repeat(500);
    let activity = build(all, &game(None, &long), "ru").unwrap();
    assert_eq!(activity.state.unwrap().chars().count(), 64);
    let tricky = "a\u{202e}b\n\tc\u{0}d\u{200b}e  ";
    let activity = build(all, &game(None, tricky), "ru").unwrap();
    assert_eq!(activity.state.as_deref(), Some("a b c d e"));
    // A name of one character or only spaces is left out.
    let activity = build(all, &game(None, " \u{202e} x "), "ru").unwrap();
    assert_eq!(activity.state, None);
    let weird = Game {
        version: &"1".repeat(300),
        loader: None,
        build_name: "",
        server: None,
        start: -5,
    };
    let activity = build(ON, &weird, "ru").unwrap();
    assert!(activity.details.chars().count() <= MAX_LINE);
    assert_eq!(activity.start, 0);
}

#[test]
fn app_ids_are_digits_only() {
    assert_eq!(
        valid_app_id(" 1234567890123456789 "),
        Some("1234567890123456789")
    );
    for bad in [
        "",
        "123",
        "12345678901234567890123",
        "123456789012345678x",
        "abc",
    ] {
        assert_eq!(valid_app_id(bad), None, "{bad}");
    }
}

/// A Discord stand-in on the other end of an in-memory channel.
async fn discord_reads(side: &mut tokio::io::DuplexStream) -> (u32, Value) {
    read_frame(side).await.unwrap()
}

#[tokio::test]
async fn the_handshake_and_status_go_as_discord_expects() {
    let (mut ours, mut theirs) = tokio::io::duplex(64 * 1024);
    let discord = tokio::spawn(async move {
        let (op, hello) = discord_reads(&mut theirs).await;
        assert_eq!(op, OP_HANDSHAKE);
        assert_eq!(hello, json!({ "v": 1, "client_id": "1234567890123456789" }));
        // A ping first: it is answered and the wait goes on.
        write_frame(&mut theirs, OP_PING, &json!({ "n": 1 }))
            .await
            .unwrap();
        write_frame(
            &mut theirs,
            OP_FRAME,
            &json!({ "cmd": "DISPATCH", "evt": "READY" }),
        )
        .await
        .unwrap();
        let (op, pong) = discord_reads(&mut theirs).await;
        assert_eq!((op, pong), (OP_PONG, json!({ "n": 1 })));
        let (op, set) = discord_reads(&mut theirs).await;
        assert_eq!(op, OP_FRAME);
        assert_eq!(set["cmd"], "SET_ACTIVITY");
        assert_eq!(set["args"]["pid"], std::process::id());
        assert_eq!(
            set["args"]["activity"]["details"],
            "Minecraft 1.21.4 · Fabric"
        );
        assert_eq!(set["args"]["activity"]["assets"]["large_image"], ICON);
        assert_eq!(
            set["args"]["activity"]["buttons"][0]["url"],
            "https://fenek.to/ru/"
        );
        assert!(set["args"]["activity"].get("state").is_none());
        write_frame(&mut theirs, OP_FRAME, &json!({ "nonce": set["nonce"] }))
            .await
            .unwrap();
        let (_, clear) = discord_reads(&mut theirs).await;
        assert_eq!(clear["args"]["activity"], Value::Null);
        write_frame(&mut theirs, OP_FRAME, &json!({}))
            .await
            .unwrap();
    });
    handshake(&mut ours, "1234567890123456789").await.unwrap();
    let activity = build(ON, &game(None, "x"), "ru").unwrap();
    set_activity(&mut ours, Some(&activity)).await.unwrap();
    set_activity(&mut ours, None).await.unwrap();
    discord.await.unwrap();
}

#[tokio::test]
async fn junk_from_the_channel_ends_the_connection() {
    // Too large a frame.
    let (mut ours, mut theirs) = tokio::io::duplex(1024);
    let mut head = OP_FRAME.to_le_bytes().to_vec();
    head.extend_from_slice(&(MAX_FRAME + 1).to_le_bytes());
    theirs.write_all(&head).await.unwrap();
    assert!(read_frame(&mut ours).await.is_err());

    // A close, an unknown opcode, a cut frame, a refusal instead of READY.
    for (op, body) in [
        (2u32, b"{}".to_vec()),
        (99, b"{}".to_vec()),
        (OP_FRAME, b"not json".to_vec()),
    ] {
        let (mut ours, mut theirs) = tokio::io::duplex(1024);
        let mut frame = op.to_le_bytes().to_vec();
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        theirs.write_all(&frame).await.unwrap();
        let mut sink = [0u8; 256];
        let drain = tokio::spawn(async move {
            let _ = theirs.read(&mut sink).await;
            theirs
        });
        assert!(handshake(&mut ours, "1234567890123456789").await.is_err());
        drop(drain.await);
    }

    let (mut ours, theirs) = tokio::io::duplex(1024);
    drop(theirs);
    assert!(read_frame(&mut ours).await.is_err());

    // Endless pings never keep the wait going.
    let (mut ours, mut theirs) = tokio::io::duplex(64 * 1024);
    for _ in 0..8 {
        write_frame(&mut theirs, OP_PING, &json!({})).await.unwrap();
    }
    assert!(read_answer(&mut ours).await.is_err());
}

#[tokio::test]
async fn the_status_follows_the_game_and_waits_for_discord() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let tries = Arc::new(AtomicUsize::new(0));
    let (to_discord, mut discord) = tokio::sync::mpsc::unbounded_channel();
    let (wanted, receiver) = watch::channel(None::<Activity>);
    let counted = Arc::clone(&tries);
    let connect = move || {
        let attempt = counted.fetch_add(1, Ordering::SeqCst);
        let to_discord = to_discord.clone();
        async move {
            // Discord is not there at first.
            if attempt == 0 {
                return None;
            }
            let (ours, mut theirs) = tokio::io::duplex(64 * 1024);
            tokio::spawn(async move {
                let _ = read_frame(&mut theirs).await;
                write_frame(&mut theirs, OP_FRAME, &json!({ "evt": "READY" }))
                    .await
                    .unwrap();
                while let Ok((_, body)) = read_frame(&mut theirs).await {
                    let _ = to_discord.send(body["args"]["activity"].clone());
                    if write_frame(&mut theirs, OP_FRAME, &json!({}))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
            Some(Box::new(ours) as Boxed)
        }
    };
    let retry = Duration::from_millis(200);
    tokio::spawn(keep(
        "1234567890123456789".into(),
        receiver,
        connect,
        Waits {
            retry,
            resend: Duration::from_secs(600),
        },
    ));
    tokio::task::yield_now().await;
    assert_eq!(tries.load(Ordering::SeqCst), 0, "no game, no connection");

    let activity = build(ON, &game(None, "x"), "en").unwrap();
    wanted.send(Some(activity)).unwrap();
    tokio::time::sleep(retry / 4).await;
    assert_eq!(tries.load(Ordering::SeqCst), 1);
    assert!(discord.try_recv().is_err());

    let shown = discord.recv().await.unwrap();
    assert_eq!(shown["details"], "Minecraft 1.21.4 · Fabric");

    wanted.send(None).unwrap();
    assert_eq!(discord.recv().await.unwrap(), Value::Null);
    tokio::time::sleep(retry * 3).await;
    assert_eq!(
        tries.load(Ordering::SeqCst),
        2,
        "nothing more once the game ended"
    );
}

#[test]
fn the_last_advancement_joins_the_status_line_clean() {
    let plain = build(ON, &game(None, "x"), "ru").unwrap();
    let shown = with_advancement(plain, "Алмазы!\u{202e}\n", "ru");
    assert_eq!(shown.state.as_deref(), Some("Последнее: Алмазы!"));
    let named = Shown {
        build_name: true,
        ..ON
    };
    let with_name = build(named, &game(None, "Моя сборка"), "en").unwrap();
    let shown = with_advancement(with_name, &"x".repeat(300), "en");
    let state = shown.state.unwrap();
    assert!(state.starts_with("Моя сборка · Last: x"));
    assert!(state.chars().count() <= MAX_LINE);
}

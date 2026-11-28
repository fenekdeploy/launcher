use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::wire::{self, Variant};
use super::*;

const A: &str = "0123456789abcdef0123456789abcdef";
const B: &str = "fedcba9876543210fedcba9876543210";
const CAPE_1: &str = "1981aad3-73a1-4c8e-8ae6-46e8d7ab6c2a";
const CAPE_2: &str = "2340c0e0-3ac8-4ee6-b18e-2c3e1f1c8b2a";

fn texture_url(id: &str) -> String {
    format!("http://textures.minecraft.net/texture/{id}")
}

fn profile_json(skin: Option<(&str, &str)>, active_cape: Option<&str>) -> Value {
    let skins: Vec<Value> = skin
        .map(|(texture, variant)| {
            vec![json!({
                "id": "6a6e65e5-76dd-4c3c-a625-162924514568",
                "state": "ACTIVE",
                "url": texture_url(texture),
                "textureKey": texture,
                "variant": variant,
            })]
        })
        .unwrap_or_default();
    let cape = |id: &str, alias: &str, texture: &str| {
        json!({
            "id": id,
            "state": if active_cape == Some(id) { "ACTIVE" } else { "INACTIVE" },
            "url": texture_url(texture),
            "alias": alias,
        })
    };
    json!({
        "id": A,
        "name": "Kotofey",
        "skins": skins,
        "capes": [cape(CAPE_1, "Migrator", "c1"), cape(CAPE_2, "Minecon 2016", "c2")],
        "profileActions": {},
    })
}

fn png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    crate::skins_import::encode(width, height, &rgba.repeat((width * height) as usize)).unwrap()
}

// ---- the wire -------------------------------------------------------------

#[test]
fn a_profile_is_read_with_its_skin_and_capes() {
    let body = profile_json(Some(("AbC1", "SLIM")), Some(CAPE_2)).to_string();
    let profile = wire::profile(body.as_bytes()).unwrap();
    assert_eq!(profile.id, A);
    let skin = profile.skin.unwrap();
    assert_eq!(skin.texture, "abc1");
    assert_eq!(skin.variant, Variant::Slim);
    assert_eq!(profile.capes.len(), 2);
    assert_eq!(profile.capes[0].name, "Migrator");
    assert!(!profile.capes[0].active);
    assert!(profile.capes[1].active);
    assert_eq!(profile.capes[1].id, CAPE_2);
    // No skin of its own: Minecraft's default.
    let bare = profile_json(None, None).to_string();
    assert_eq!(wire::profile(bare.as_bytes()).unwrap().skin, None);
}

#[test]
fn junk_in_a_profile_is_dropped_or_refused() {
    for junk in [
        b"".to_vec(),
        b"<html>".to_vec(),
        json!({ "id": "../x", "skins": [] })
            .to_string()
            .into_bytes(),
        json!({ "name": "no id" }).to_string().into_bytes(),
        vec![b' '; wire::MAX_BYTES + 1],
    ] {
        assert!(wire::profile(&junk).is_none());
    }
    let skin = |url: &str| {
        json!({ "id": A, "skins": [{ "state": "ACTIVE", "url": url, "variant": "CLASSIC" }] })
            .to_string()
    };
    for url in [
        "http://evil.example/texture/abc",
        "http://textures.minecraft.net.evil.example/texture/abc",
        "http://textures.minecraft.net/texture/abc?x=1",
        "http://textures.minecraft.net/texture/../../x",
        "file:///etc/passwd",
        &format!("http://textures.minecraft.net/texture/{}", "a".repeat(65)),
    ] {
        let profile = wire::profile(skin(url).as_bytes()).unwrap();
        assert_eq!(profile.skin, None, "{url}");
    }
    let capes = json!({ "id": A, "capes": [
        { "id": "../../x", "state": "ACTIVE", "url": texture_url("c1"), "alias": "Bad id" },
        { "id": CAPE_1, "state": "ACTIVE", "url": "http://evil.example/texture/c1", "alias": "Bad host" },
        { "id": CAPE_2, "state": "ACTIVE", "url": texture_url("c2"), "alias": "\u{202E}\u{200B} " },
        { "id": CAPE_2, "state": "ACTIVE", "url": texture_url("c2"), "alias": format!("{}\u{202E}", "M".repeat(100)) },
        { "id": CAPE_2, "state": "ACTIVE", "url": texture_url("c3"), "alias": "Twice" },
        { "id": "3340c0e0-3ac8-4ee6-b18e-2c3e1f1c8b2a", "state": "ACTIVE", "url": texture_url("c4"), "alias": "Second active" },
    ]});
    let profile = wire::profile(capes.to_string().as_bytes()).unwrap();
    assert_eq!(profile.capes.len(), 2);
    assert_eq!(profile.capes[0].name, "M".repeat(wire::CAPE_NAME_CHARS));
    assert!(profile.capes[0].active);
    // Only one cape is worn at a time.
    assert!(!profile.capes[1].active);
    let many: Vec<Value> = (0..200)
        .map(|n| json!({ "id": format!("{n:032x}"), "state": "INACTIVE", "url": texture_url("c1"), "alias": "C" }))
        .collect();
    let profile = wire::profile(json!({ "id": A, "capes": many }).to_string().as_bytes()).unwrap();
    assert_eq!(profile.capes.len(), wire::MAX_CAPES);
}

#[test]
fn an_upload_is_two_fields_with_a_boundary_not_in_the_png() {
    let picture = png(64, 64, [1, 2, 3, 255]);
    let (kind, body) = wire::upload_body(&picture, Variant::Slim);
    let boundary = kind.strip_prefix("multipart/form-data; boundary=").unwrap();
    let text = String::from_utf8_lossy(&body);
    assert!(text.starts_with(&format!("--{boundary}\r\n")));
    assert!(text.contains("name=\"variant\"\r\n\r\nslim\r\n"));
    assert!(
        text.contains("name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n")
    );
    assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
    assert!(body.windows(picture.len()).any(|w| w == picture.as_slice()));
    // A PNG that holds the usual boundary gets another one.
    let mut tricky = picture.clone();
    tricky.extend_from_slice(b"----LauncherSkinUpload7d3f9a1c");
    let (kind, _) = wire::upload_body(&tricky, Variant::Classic);
    let boundary = kind.strip_prefix("multipart/form-data; boundary=").unwrap();
    assert!(
        !tricky
            .windows(boundary.len())
            .any(|w| w == boundary.as_bytes())
    );
}

// ---- the service against a local server -----------------------------------

#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

type Reply = (u16, String);
type Handler = Arc<dyn Fn(&Seen) -> Reply + Send + Sync>;

struct Server {
    base: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    handler: Arc<Mutex<Handler>>,
}

impl Server {
    async fn start(handler: Handler) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let handler = Arc::new(Mutex::new(handler));
        let (s, h) = (Arc::clone(&seen), Arc::clone(&handler));
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let (s, h) = (Arc::clone(&s), Arc::clone(&h));
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let (head, mut body) = loop {
                        let n = stream.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            break (
                                String::from_utf8_lossy(&buf[..i]).to_string(),
                                buf[i + 4..].to_vec(),
                            );
                        }
                    };
                    let mut lines = head.lines();
                    let first: Vec<&str> = lines.next().unwrap_or("").split(' ').collect();
                    let headers: HashMap<String, String> = lines
                        .filter_map(|l| l.split_once(": "))
                        .map(|(k, v)| (k.to_ascii_lowercase(), v.to_owned()))
                        .collect();
                    let length: usize = headers
                        .get("content-length")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    while body.len() < length {
                        let n = stream.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        body.extend_from_slice(&chunk[..n]);
                    }
                    let seen = Seen {
                        method: first.first().unwrap_or(&"").to_string(),
                        path: first.get(1).unwrap_or(&"").to_string(),
                        headers,
                        body,
                    };
                    s.lock().unwrap().push(seen.clone());
                    let handler = Arc::clone(&*h.lock().unwrap());
                    let (status, body) = handler(&seen);
                    let response = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base,
            seen,
            handler,
        }
    }

    fn set(&self, handler: Handler) {
        *self.handler.lock().unwrap() = handler;
    }

    fn take(&self) -> Vec<Seen> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }
}

struct FakeHost {
    accounts: Mutex<Vec<Person>>,
    root: tempfile::TempDir,
    tokens: AtomicUsize,
    fresh_tokens: AtomicUsize,
    /// Mojang's textures by id.
    textures: Mutex<HashMap<String, Vec<u8>>>,
}

impl FakeHost {
    fn new() -> Arc<Self> {
        let mut textures = HashMap::new();
        textures.insert("aaa".to_owned(), png(64, 64, [200, 0, 0, 255]));
        textures.insert("bbb".to_owned(), png(64, 64, [0, 200, 0, 255]));
        textures.insert("c1".to_owned(), png(64, 32, [0, 0, 200, 255]));
        textures.insert("c2".to_owned(), png(64, 32, [9, 9, 9, 255]));
        Arc::new(Self {
            accounts: Mutex::new(vec![
                Person {
                    id: A.into(),
                    name: "Kotofey".into(),
                },
                Person {
                    id: B.into(),
                    name: "Second".into(),
                },
            ]),
            root: tempfile::tempdir().unwrap(),
            tokens: AtomicUsize::new(0),
            fresh_tokens: AtomicUsize::new(0),
            textures: Mutex::new(textures),
        })
    }
}

impl Host for FakeHost {
    fn token(
        &self,
        _profile_id: &str,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>> {
        Box::pin(async move {
            let n = if fresh {
                self.fresh_tokens.fetch_add(1, Ordering::SeqCst) + 100
            } else {
                self.tokens.fetch_add(1, Ordering::SeqCst)
            };
            Ok(SecretString::new(format!("token-{n}")))
        })
    }
    fn accounts(&self) -> Vec<Person> {
        self.accounts.lock().unwrap().clone()
    }
    fn selected(&self) -> Option<String> {
        None
    }
    fn root(&self) -> Option<PathBuf> {
        Some(self.root.path().to_path_buf())
    }
    fn texture(&self, id: &str) -> BoxFuture<'_, Option<Vec<u8>>> {
        let png = self.textures.lock().unwrap().get(id).cloned();
        Box::pin(async move { png })
    }
    fn now(&self) -> i64 {
        1_800_000_000
    }
}

/// A profile service that keeps what is worn, as Mojang's does.
fn mojang(worn: Arc<Mutex<(Option<String>, Option<String>)>>) -> Handler {
    Arc::new(move |seen: &Seen| {
        let mut worn = worn.lock().unwrap();
        match (seen.method.as_str(), seen.path.as_str()) {
            ("GET", "/minecraft/profile") => {}
            ("POST", "/minecraft/profile/skins") => worn.0 = Some("bbb".into()),
            ("PUT", "/minecraft/profile/capes/active") => {
                let body: Value = serde_json::from_slice(&seen.body).unwrap_or_default();
                worn.1 = body["capeId"].as_str().map(str::to_owned);
            }
            ("DELETE", "/minecraft/profile/capes/active") => worn.1 = None,
            _ => return (404, String::new()),
        }
        let skin = worn.0.clone();
        let cape = worn.1.clone();
        (
            200,
            profile_json(skin.as_deref().map(|t| (t, "CLASSIC")), cape.as_deref()).to_string(),
        )
    })
}

async fn setup() -> (Server, Arc<FakeHost>, McSkin) {
    let worn = Arc::new(Mutex::new((
        Some("aaa".to_owned()),
        Some(CAPE_1.to_owned()),
    )));
    let server = Server::start(mojang(worn)).await;
    let host = FakeHost::new();
    let skin = McSkin::new(Api::local(&server.base), Arc::clone(&host) as Arc<dyn Host>);
    (server, host, skin)
}

fn decoded_upload(seen: &Seen) -> (String, (u32, u32)) {
    let kind = seen.headers.get("content-type").unwrap();
    let boundary = kind.strip_prefix("multipart/form-data; boundary=").unwrap();
    let body = &seen.body;
    let variant = if body.windows(9).any(|w| w == b"\r\nslim\r\n-") {
        "slim"
    } else {
        "classic"
    };
    let start = body
        .windows(4)
        .enumerate()
        .filter(|(_, w)| *w == b"\r\n\r\n")
        .nth(1)
        .map(|(i, _)| i + 4)
        .unwrap();
    let end = body.len() - format!("\r\n--{boundary}--\r\n").len();
    let decoder = png::Decoder::new(Cursor::new(&body[start..end]));
    let reader = decoder.read_info().unwrap();
    (variant.into(), (reader.info().width, reader.info().height))
}

#[tokio::test]
async fn the_view_shows_the_skin_capes_and_nothing_kept_yet() {
    let (server, _host, skin) = setup().await;
    let view = skin.view(None).await.unwrap();
    assert_eq!(view.account.id, A);
    assert_eq!(view.accounts.len(), 2);
    let worn = view.skin.unwrap();
    assert!(worn.src.unwrap().starts_with("data:image/png;base64,"));
    assert!(!worn.slim);
    assert_eq!(view.capes.len(), 2);
    assert!(view.capes[0].worn && view.capes[0].src.is_some());
    assert!(view.history.is_empty());
    assert!(!view.changed_elsewhere);
    let seen = server.take();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].headers["authorization"], "Bearer token-0");
    // Another saved account may be asked for; one that is not saved may not.
    assert_eq!(skin.view(Some(B)).await.unwrap().account.id, B);
    assert_eq!(
        skin.view(Some("f".repeat(32).as_str())).await.err(),
        Some(Problem::NoAccount)
    );
    *_host.accounts.lock().unwrap() = Vec::new();
    assert_eq!(skin.view(None).await.err(), Some(Problem::NoAccount));
}

#[tokio::test]
async fn a_skin_put_on_keeps_the_one_before_and_goes_as_64_by_64() {
    let (server, host, skin) = setup().await;
    // An HD animation of two frames.
    let hd = png(128, 256, [10, 20, 30, 255]);
    let view = skin.wear(A, &hd, true).await.unwrap();
    let seen = server.take();
    let methods: Vec<&str> = seen.iter().map(|s| s.method.as_str()).collect();
    assert_eq!(methods, ["GET", "POST"]);
    assert_eq!(decoded_upload(&seen[1]), ("slim".into(), (64, 64)));
    // The skin worn before is kept, and offered back.
    assert_eq!(view.history.len(), 1);
    assert!(!view.history[0].slim);
    assert!(!view.changed_elsewhere);
    let dir = history::folder(host.root.path(), A).unwrap();
    assert_eq!(history::load(&dir).set.as_deref(), Some("bbb"));
    // Put back: the kept one goes up, and the one it replaced is kept in turn.
    let key = view.history[0].key.clone();
    let back = skin.restore(A, &key).await.unwrap();
    let seen = server.take();
    assert_eq!(seen.last().unwrap().method, "POST");
    assert_eq!(
        decoded_upload(seen.last().unwrap()),
        ("classic".into(), (64, 64))
    );
    assert_eq!(history::load(&dir).skins.len(), 2);
    // The fake service wears "bbb" again: that one is not offered as a kept one.
    assert_eq!(back.history.len(), 1);
    assert_eq!(
        skin.restore(A, &"0".repeat(64)).await.err(),
        Some(Problem::Gone)
    );
    assert_eq!(
        skin.restore(A, "../history").await.err(),
        Some(Problem::Gone)
    );
}

#[tokio::test]
async fn what_is_not_a_skin_is_never_sent() {
    let (server, _host, skin) = setup().await;
    for junk in [
        Vec::new(),
        b"not a png".to_vec(),
        png(64, 48, [0, 0, 0, 255]),
        png(100, 100, [0, 0, 0, 255]),
    ] {
        assert_eq!(
            skin.wear(A, &junk, false).await.err(),
            Some(Problem::NotASkin)
        );
    }
    assert!(server.take().is_empty());
}

#[tokio::test]
async fn a_refused_token_is_renewed_once() {
    let (server, host, skin) = setup().await;
    server.set(Arc::new(|seen: &Seen| {
        if seen.headers["authorization"] == "Bearer token-100" {
            (
                200,
                profile_json(Some(("aaa", "CLASSIC")), None).to_string(),
            )
        } else {
            (401, String::new())
        }
    }));
    assert!(skin.view(None).await.is_ok());
    assert_eq!(host.fresh_tokens.load(Ordering::SeqCst), 1);
    server.set(Arc::new(|_: &Seen| (401, String::new())));
    assert_eq!(skin.view(None).await.err(), Some(Problem::SignIn));
    assert_eq!(host.fresh_tokens.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn refusals_are_said_and_never_retried() {
    let (server, _host, skin) = setup().await;
    let cases: [(u16, Problem); 5] = [
        (429, Problem::RateLimited),
        (404, Problem::NoMinecraft),
        (403, Problem::NoMinecraft),
        (500, Problem::Server),
        (302, Problem::Server),
    ];
    for (status, problem) in cases {
        server.take();
        server.set(Arc::new(move |_: &Seen| (status, "{}".into())));
        assert_eq!(skin.view(None).await.err(), Some(problem), "{status}");
        assert_eq!(server.take().len(), 1, "{status}");
    }
    // Mojang refusing the upload itself.
    server.set(Arc::new(|seen: &Seen| {
        if seen.method == "POST" {
            (400, r#"{"errorMessage":"bad"}"#.into())
        } else {
            (
                200,
                profile_json(Some(("aaa", "CLASSIC")), None).to_string(),
            )
        }
    }));
    let skin_png = png(64, 64, [1, 1, 1, 255]);
    assert_eq!(
        skin.wear(A, &skin_png, false).await.err(),
        Some(Problem::Refused)
    );
    // An answer too long or not a profile.
    server.set(Arc::new(|_: &Seen| (200, " ".repeat(wire::MAX_BYTES + 10))));
    assert_eq!(skin.view(None).await.err(), Some(Problem::Server));
    server.set(Arc::new(|_: &Seen| (200, "[1,2]".into())));
    assert_eq!(skin.view(None).await.err(), Some(Problem::Server));
}

#[tokio::test]
async fn only_the_accounts_own_capes_are_worn() {
    let (server, _host, skin) = setup().await;
    let view = skin.cape(A, Some(CAPE_2)).await.unwrap();
    assert!(view.capes[1].worn && !view.capes[0].worn);
    let seen = server.take();
    let put = seen.last().unwrap();
    assert_eq!(put.method, "PUT");
    assert_eq!(
        serde_json::from_slice::<Value>(&put.body).unwrap(),
        json!({ "capeId": CAPE_2 })
    );
    let none = skin.cape(A, None).await.unwrap();
    assert!(none.capes.iter().all(|c| !c.worn));
    assert_eq!(server.take().last().unwrap().method, "DELETE");
    // A cape the account does not have, or no id at all, asks nothing but the profile.
    let other = "4340c0e0-3ac8-4ee6-b18e-2c3e1f1c8b2a";
    assert_eq!(skin.cape(A, Some(other)).await.err(), Some(Problem::Gone));
    for junk in ["../../x", "", "1981aad3-73a1-4c8e-8ae6-46e8d7ab6c2a/../x"] {
        assert_eq!(skin.cape(A, Some(junk)).await.err(), Some(Problem::Gone));
    }
    assert!(server.take().iter().all(|s| s.method == "GET"));
}

#[tokio::test]
async fn a_change_on_minecraft_net_shows_until_seen() {
    let (_server, host, skin) = setup().await;
    let dir = history::folder(host.root.path(), A).unwrap();
    history::set(&dir, Some("ccc")).unwrap();
    assert!(skin.view(None).await.unwrap().changed_elsewhere);
    assert!(!skin.seen(A).await.unwrap().changed_elsewhere);
    assert!(!skin.view(None).await.unwrap().changed_elsewhere);
}

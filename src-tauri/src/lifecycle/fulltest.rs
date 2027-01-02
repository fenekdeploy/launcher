//! The full test's own build (stage 3): only a build with the
//! `fulltest` feature, made by the Full test workflow on its Windows machine and never
//! given to a player, opens the main window's WebView2 debugging port, so that the test
//! drives the launcher's real window. WebView2 takes no such switch from its environment
//! variable or policy once the app sets its own arguments, as wry does.
//!
//! The port comes from `LAUNCHER_FULLTEST_PORT`, a number from 1024 to 65535 and nothing
//! else; WebView2 listens on 127.0.0.1 only. WebView2 shares one browser per data folder,
//! and windows with other arguments may not share it, so the main window then keeps its
//! pages' data in a folder of its own beside the launcher (the test's portable folder),
//! and the other windows keep theirs.
//!
//! On macOS and Linux the system's web view has no such port, so the same build opens a
//! bridge of its own instead (`bridge`): a socket on 127.0.0.1 through which the test runs
//! scripts in the main window and reads their answers, lists, closes and sizes the
//! launcher's windows, after a secret only the test knows; and a script the test wrote
//! (its gate) goes into the main window before the page's own on each load.

/// The variable that names the port.
pub const PORT_VARIABLE: &str = "LAUNCHER_FULLTEST_PORT";

/// wry's own arguments, which a window's arguments replace: no mini menu and no
/// SmartScreen (wry 0.57 `webview2::create_environment`), and media that plays
/// without a press, as Tauri's windows have it.
const WRY_ARGUMENTS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
     --autoplay-policy=no-user-gesture-required";

/// The variable that names the folder the test's launcher takes for its own one
/// (`location::app_folders`): the test of a move to another disk
/// (.github/fulltest/move.ps1) needs a launcher with the default data folder, which
/// on a person's computer is their own launcher's.
pub const HOME_VARIABLE: &str = "LAUNCHER_FULLTEST_HOME";

/// The launcher's own folder the test names. When it names one that will not do, the
/// launcher ends here, before any data is opened: the usual folder is the owner's.
pub fn home() -> Option<std::path::PathBuf> {
    match folder_from(std::env::var_os(HOME_VARIABLE)) {
        Ok(home) => home,
        Err(refused) => {
            eprintln!("{refused}");
            std::process::exit(2);
        }
    }
}

/// None without the variable; otherwise a whole path of a folder that is there, or a refusal.
fn folder_from(
    value: Option<std::ffi::OsString>,
) -> Result<Option<std::path::PathBuf>, &'static str> {
    let Some(folder) = value.map(std::path::PathBuf::from) else {
        return Ok(None);
    };
    if folder.is_absolute() && folder.is_dir() {
        Ok(Some(folder))
    } else {
        Err("the test's folder for the launcher is not there")
    }
}

/// The variable that names a folder the launcher takes for a second disk when the
/// computer has none: a disk of the test's own would need an administrator's rights.
pub const DISK_VARIABLE: &str = "LAUNCHER_FULLTEST_DISK";

/// The folder that stands for a second disk, when the test names a whole one.
pub fn second_disk() -> Option<std::path::PathBuf> {
    folder_from(std::env::var_os(DISK_VARIABLE)).ok().flatten()
}

/// The main window's WebView2 arguments with the debugging port, and the data folder
/// they need, when the variable names a port. With [`home`] it is that folder, where a
/// player's launcher keeps it.
pub fn browser_arguments() -> Option<(String, std::path::PathBuf)> {
    let arguments = arguments_for(std::env::var(PORT_VARIABLE).ok().as_deref())?;
    if let Some(home) = home() {
        return Some((arguments, home));
    }
    let beside = std::env::current_exe().ok()?.parent()?.to_path_buf();
    Some((
        arguments,
        beside.join("launcher-data").join("fulltest-webview"),
    ))
}

/// In a test run (the variable names a port), the WebView2 data folder of another of the
/// launcher's windows: beside the launcher too, so nothing of the window reaches the
/// computer's own profile and the folder goes with the test's.
pub fn data_folder(window: &str) -> Option<std::path::PathBuf> {
    arguments_for(std::env::var(PORT_VARIABLE).ok().as_deref())?;
    if window.is_empty() || !window.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let beside = std::env::current_exe().ok()?.parent()?.to_path_buf();
    Some(
        beside
            .join("launcher-data")
            .join(format!("fulltest-webview-{window}")),
    )
}

/// The variable that names a file with a number of bytes: the free space the update
/// check is to believe, since a test cannot fill the disk of a shared computer.
pub const FREE_VARIABLE: &str = "LAUNCHER_FULLTEST_FREE";

/// The free space the test names, read anew each time.
pub fn free_space() -> Option<u64> {
    free_from(std::path::Path::new(&std::env::var_os(FREE_VARIABLE)?))
}

fn free_from(file: &std::path::Path) -> Option<u64> {
    let text = std::fs::read_to_string(file).ok()?;
    let digits = text.trim();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn arguments_for(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.is_empty() || value.len() > 5 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port: u16 = value.parse().ok()?;
    (port >= 1024).then(|| format!("{WRY_ARGUMENTS} --remote-debugging-port={port}"))
}

/// The bridge of macOS and Linux (see the module's words above).
#[cfg(all(not(windows), desktop))]
pub mod bridge {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::sync::mpsc;
    use std::time::Duration;

    /// How long a new connection has to send the secret.
    const SECRET_WAIT: Duration = Duration::from_secs(5);

    use serde::Deserialize;
    use serde_json::{Value, json};
    use tauri::{AppHandle, Manager, Runtime};

    use crate::lifecycle::MAIN_WINDOW;

    /// The variable that names the bridge's port, as `PORT_VARIABLE` names WebView2's.
    pub const BRIDGE_VARIABLE: &str = "LAUNCHER_FULLTEST_BRIDGE";
    /// The test's secret: the first line on the socket, or it is closed.
    pub const TOKEN_VARIABLE: &str = "LAUNCHER_FULLTEST_TOKEN";
    /// The file of the script that goes in before the page's own (the test's gate).
    pub const SCRIPT_VARIABLE: &str = "LAUNCHER_FULLTEST_SCRIPT";

    /// A line the test sends (one request) or the script file, at most.
    const MAX_LINE: u64 = 1 << 20;
    const MAX_SCRIPT: u64 = 512 << 10;
    /// How long a script may take to answer.
    const EVAL_WAIT: Duration = Duration::from_secs(30);

    /// The port and the secret, when both are given and plain.
    pub fn settings() -> Option<(u16, String)> {
        settings_from(
            std::env::var(BRIDGE_VARIABLE).ok().as_deref(),
            std::env::var(TOKEN_VARIABLE).ok().as_deref(),
        )
    }

    fn settings_from(port: Option<&str>, token: Option<&str>) -> Option<(u16, String)> {
        let port = port?;
        if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let port: u16 = port.parse().ok().filter(|p| *p >= 1024)?;
        let token = token?;
        let plain =
            (32..=128).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_hexdigit());
        plain.then(|| (port, token.to_ascii_lowercase()))
    }

    /// The script for the main window's every load, when the bridge is on and the file
    /// is there and small enough; it is read once, at the window's making.
    pub fn script() -> Option<String> {
        settings()?;
        let path = std::env::var_os(SCRIPT_VARIABLE)?;
        let file = std::fs::File::open(path).ok()?;
        let mut text = String::new();
        file.take(MAX_SCRIPT + 1).read_to_string(&mut text).ok()?;
        (text.len() as u64 <= MAX_SCRIPT).then_some(text)
    }

    /// Opens the bridge when the variables name it. One test at a time: a second
    /// connection waits until the first is over.
    pub fn start<R: Runtime>(app: &AppHandle<R>) {
        let Some((port, token)) = settings() else {
            return;
        };
        let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) else {
            eprintln!("full test: the bridge's port is taken");
            return;
        };
        let app = app.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                serve(&app, stream, &token);
            }
        });
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        id: u64,
        op: String,
        #[serde(default)]
        js: Option<String>,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        height: Option<f64>,
    }

    fn serve<R: Runtime>(app: &AppHandle<R>, stream: TcpStream, token: &str) {
        let Ok(mut out) = stream.try_clone() else {
            return;
        };
        // Connections are served one at a time: one that says nothing never holds the
        // bridge for longer than the secret takes to arrive.
        if stream.set_read_timeout(Some(SECRET_WAIT)).is_err() {
            return;
        }
        let mut lines = BufReader::new(stream);
        let mut first = String::new();
        if (&mut lines).take(256).read_line(&mut first).is_err() || !same(first.trim(), token) {
            return;
        }
        if lines.get_ref().set_read_timeout(None).is_err() {
            return;
        }
        loop {
            let mut line = String::new();
            match (&mut lines).take(MAX_LINE + 1).read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(n) if n as u64 > MAX_LINE => return,
                Ok(_) => {}
            }
            let answer = match serde_json::from_str::<Request>(&line) {
                Ok(request) => {
                    let id = request.id;
                    match handle(app, request) {
                        Ok(value) => json!({ "id": id, "value": value }),
                        Err(error) => json!({ "id": id, "error": error }),
                    }
                }
                Err(_) => json!({ "id": null, "error": "not a request" }),
            };
            if writeln!(out, "{answer}").is_err() {
                return;
            }
        }
    }

    /// The script made to answer its value as JSON text, made by the page. The web view
    /// hands a script's value to wry, which on macOS writes it as JSON with Foundation
    /// and panics on what Foundation cannot write (NaN, an infinity, a date: NSError 3852,
    /// "property list write invalid", which closed the launcher on the Mac mini); a
    /// string it always can. JSON.stringify writes NaN as null and a date as its text.
    fn as_json_text(js: &str) -> String {
        format!(
            "(() => {{ const v = ({js}\n); return JSON.stringify(v === undefined ? null : v) ?? 'null'; }})()"
        )
    }

    /// The script's value from wry's answer: its JSON text, given back as a JSON string.
    /// Anything else (the script threw, or its value could not be written) is null.
    fn value_of(answer: &str) -> Value {
        match serde_json::from_str::<Value>(answer) {
            Ok(Value::String(text)) => serde_json::from_str(&text).unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }

    /// The secret compared in full, whatever differs first.
    fn same(given: &str, token: &str) -> bool {
        given.len() == token.len()
            && given
                .bytes()
                .zip(token.bytes())
                .fold(0u8, |d, (a, b)| d | (a.to_ascii_lowercase() ^ b))
                == 0
    }

    fn handle<R: Runtime>(app: &AppHandle<R>, request: Request) -> Result<Value, String> {
        match request.op.as_str() {
            // A script in the main window; its value as JSON (a promise is not awaited:
            // the test keeps its answer in the page and asks again).
            "eval" => {
                let js = request.js.ok_or("no script")?;
                let window = app
                    .get_webview_window(MAIN_WINDOW)
                    .ok_or("no main window")?;
                let (sent, answer) = mpsc::channel();
                window
                    .eval_with_callback(as_json_text(&js), move |value| {
                        let _ = sent.send(value);
                    })
                    .map_err(|_| "the script was not run")?;
                let text = answer.recv_timeout(EVAL_WAIT).map_err(|_| "no answer")?;
                Ok(value_of(&text))
            }
            // The launcher's windows, by their labels.
            "windows" => Ok(json!(app.webview_windows().keys().collect::<Vec<_>>())),
            // One of them closed again (one a press opened); never the main window.
            "close" => {
                let label = request.label.ok_or("no window")?;
                if label == MAIN_WINDOW {
                    return Err("the main window stays".into());
                }
                let window = app.get_webview_window(&label).ok_or("no such window")?;
                window.close().map_err(|_| "not closed")?;
                Ok(Value::Bool(true))
            }
            // The main window's size in the interface's pixels, as the pass's size.
            "size" => {
                let (width, height) = (
                    request.width.ok_or("no size")?,
                    request.height.ok_or("no size")?,
                );
                if !(320.0..=4000.0).contains(&width) || !(320.0..=4000.0).contains(&height) {
                    return Err("not a window's size".into());
                }
                let window = app
                    .get_webview_window(MAIN_WINDOW)
                    .ok_or("no main window")?;
                window
                    .set_size(tauri::LogicalSize::new(width, height))
                    .map_err(|_| "not sized")?;
                Ok(Value::Bool(true))
            }
            _ => Err("no such operation".into()),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_value_comes_back_as_the_json_text_the_page_wrote() {
            assert_eq!(
                value_of(r#""{\"v\":1,\"log\":[]}""#),
                json!({ "v": 1, "log": [] })
            );
            assert_eq!(value_of(r#""true""#), Value::Bool(true));
            assert_eq!(value_of(r#""null""#), Value::Null);
            // The script threw, or its value was not JSON text.
            for answer in ["", "null", "12", "{}", r#""not json""#, "not json"] {
                assert_eq!(value_of(answer), Value::Null, "{answer}");
            }
            let js = as_json_text("setTimeout(() => location.reload(), 0), true // note");
            assert!(js.starts_with("(() => { const v = (setTimeout"));
            assert!(js.contains("// note\n); return JSON.stringify("));
        }

        #[test]
        fn the_bridge_opens_only_on_a_plain_port_and_secret() {
            let token = "0123456789abcdef0123456789ABCDEF";
            assert_eq!(
                settings_from(Some("9333"), Some(token)),
                Some((9333, token.to_ascii_lowercase()))
            );
            for (port, token) in [
                (None, Some(token)),
                (Some("9333"), None),
                (Some("80"), Some(token)),
                (Some("65536"), Some(token)),
                (Some("9333 "), Some(token)),
                (Some("9333"), Some("short")),
                (Some("9333"), Some("0123456789abcdef0123456789abcdeg")),
                (Some("9333"), Some("0123456789abcdef0123456789abcdef\n")),
            ] {
                assert_eq!(settings_from(port, token), None, "{port:?} {token:?}");
            }
        }

        #[test]
        fn the_secret_is_compared_whole() {
            let token = "0123456789abcdef0123456789abcdef";
            assert!(same(token, token));
            assert!(same(&token.to_ascii_uppercase(), token));
            assert!(!same(&token[..31], token));
            assert!(!same("1123456789abcdef0123456789abcdef", token));
            assert!(!same("", token));
        }

        #[test]
        fn a_request_is_strict() {
            assert!(serde_json::from_str::<Request>(r#"{"id":1,"op":"eval","js":"1"}"#).is_ok());
            assert!(
                serde_json::from_str::<Request>(r#"{"id":1,"op":"eval","shell":"x"}"#).is_err()
            );
            assert!(serde_json::from_str::<Request>(r#"{"op":"eval"}"#).is_err());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_space_is_a_plain_number_in_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("free");
        assert_eq!(free_from(&file), None);
        for (text, free) in [("52428800\n", Some(52_428_800)), ("", None), ("-1", None)] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(free_from(&file), free, "{text:?}");
        }
    }

    #[test]
    fn a_wrong_folder_is_refused_and_never_the_usual_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_path_buf();
        assert_eq!(folder_from(None), Ok(None));
        assert_eq!(folder_from(Some(path.clone().into())), Ok(Some(path)));
        for junk in ["", "launcher-home", ".."] {
            assert!(folder_from(Some(junk.into())).is_err(), "{junk:?}");
        }
        assert!(folder_from(Some(dir.path().join("not-there").into())).is_err());
    }

    #[test]
    fn only_a_plain_port_opens_debugging() {
        assert_eq!(
            arguments_for(Some("9222")).as_deref(),
            Some(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                 --autoplay-policy=no-user-gesture-required --remote-debugging-port=9222"
            )
        );
        for junk in [
            None,
            Some(""),
            Some("80"),
            Some("1023"),
            Some("65536"),
            Some("099999"),
            Some("+9222"),
            Some("9222 --load-extension=x"),
            Some("9222\n"),
            Some("-1"),
        ] {
            assert_eq!(arguments_for(junk), None, "{junk:?}");
        }
    }
}

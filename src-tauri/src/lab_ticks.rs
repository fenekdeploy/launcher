//! Debug builds on a phone only: a heartbeat of the window's two loops for the phone
//! lab's play test (level 4). Every two seconds it asks the
//! window's event loop to run a task (it counts the tasks that ran) and asks the
//! WebView for its address, which goes through Android's main thread and back (it
//! counts the answers and the failures). It also hands the WebView a JNI task the way an
//! evaluation goes (the window's loop, then Android's main thread) and counts what that
//! thread found: the WebView, the activity without it, or neither. The counts go into
//! `lab-ticks` beside the launcher's log; the test reads them before the game and after
//! it, to see which link stops answering. Numbers only.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

const FILE: &str = "lab-ticks";
const EVERY: Duration = Duration::from_secs(2);

/// What the WebView's own thread found for the window, by kind: the WebView there, the
/// activity there without its WebView, or neither.
#[derive(Default)]
struct Found {
    runtime: AtomicU64,
    webview: AtomicU64,
    no_webview: AtomicU64,
    no_activity: AtomicU64,
}

pub fn start<R: Runtime>(app: AppHandle<R>, logs: PathBuf) {
    let ran = Arc::new(AtomicU64::new(0));
    let found = Arc::new(Found::default());
    let _ = std::thread::Builder::new()
        .name("lab-ticks".into())
        .spawn(move || {
            let (mut asked, mut answered, mut failed) = (0u64, 0u64, 0u64);
            loop {
                std::thread::sleep(EVERY);
                asked += 1;
                let task = Arc::clone(&ran);
                crate::lifecycle::queue_on_main_thread(&app, move || {
                    task.fetch_add(1, Ordering::Relaxed);
                });
                let window = app.get_webview_window(crate::lifecycle::MAIN_WINDOW);
                match window.as_ref().map(|window| window.url()) {
                    Some(Ok(_)) => answered += 1,
                    _ => failed += 1,
                }
                // The same way an evaluation goes: the window's loop finds the WebView
                // (runtime), then Android's main thread looks for its activity and WebView.
                if let Some(window) = window {
                    let seen = Arc::clone(&found);
                    let _ = window.with_webview(move |platform| {
                        seen.runtime.fetch_add(1, Ordering::Relaxed);
                        platform.jni_handle().exec(move |_, activity, webview| {
                            let kind = if activity.is_null() {
                                &seen.no_activity
                            } else if webview.is_null() {
                                &seen.no_webview
                            } else {
                                &seen.webview
                            };
                            kind.fetch_add(1, Ordering::Relaxed);
                        });
                    });
                }
                let text = format!(
                    "asked {asked} loop {} webview {answered} failed {failed} runtime {} jni {} nowebview {} noactivity {}\n",
                    ran.load(Ordering::Relaxed),
                    found.runtime.load(Ordering::Relaxed),
                    found.webview.load(Ordering::Relaxed),
                    found.no_webview.load(Ordering::Relaxed),
                    found.no_activity.load(Ordering::Relaxed),
                );
                let _ = std::fs::write(logs.join(FILE), text);
            }
        });
}

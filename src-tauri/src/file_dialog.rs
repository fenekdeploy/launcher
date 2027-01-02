//! The system's file dialog for every pick and save of the core.
//!
//! A computer's dialog gives a path, and the command reads or writes it as before. A
//! phone's gives a `content://` address of another app's document, which is no path:
//! there the pick goes through the app's own Kotlin side (`to.fenek.launcher.files.FilesPlugin`,
//! [`phone`]), which copies the picked document into the app's cache
//! (`cache/picked/<random>/<clean name>`) within the command's size limit and hands over
//! that copy's path. The command then reads it with the same code and checks as on a
//! computer, and the copy goes when the [`Picked`] does. A save on a phone is written to
//! the cache first ([`SaveTarget::path`]), then poured into the document the player made
//! in the system's dialog ([`SaveTarget::finish`]); a save that is not finished leaves no
//! empty document behind.
//!
//! The webview never names a path or an address: the dialog is the player's, and the
//! Kotlin side writes only into a document its own dialog just made.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Runtime};

#[cfg(target_os = "android")]
pub mod phone;
#[cfg(target_os = "android")]
pub mod phone_move;

/// What a pick or a save may come to besides a file or Cancel. Each command says it in
/// its own error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileProblem {
    /// The picked file is larger than the command takes.
    TooLarge,
    /// The phone has no room for the copy.
    NoSpace,
    /// The file could not be read or written.
    Unreadable,
    /// The dialog itself failed.
    Failed,
}

impl FileProblem {
    /// The words for a [`crate::error::LauncherError`].
    pub fn launcher_error(self) -> crate::error::LauncherError {
        use crate::error::{ErrorCode, LauncherError};
        match self {
            Self::TooLarge => LauncherError::new(ErrorCode::InvalidInput, "The file is too large."),
            Self::NoSpace => LauncherError::new(
                ErrorCode::DiskFull,
                "There isn’t enough free space for the file.",
            ),
            Self::Unreadable => {
                LauncherError::new(ErrorCode::StorageError, "Couldn’t read the file.")
            }
            Self::Failed => LauncherError::internal("Couldn’t open the file picker."),
        }
    }
}

/// The kinds of file a dialog shows, by their extensions (without the dot).
#[derive(Debug, Clone, Copy)]
pub struct Filter {
    pub name: &'static str,
    pub extensions: &'static [&'static str],
}

/// A file the player picked: its path, and on a phone the copy that goes with it.
#[derive(Debug)]
pub struct Picked {
    path: PathBuf,
    /// The copy's own folder on a phone, removed with the guard; none on a computer.
    guard: PickedGuard,
}

impl Picked {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The path, for code that takes it by value; a phone's copy goes once the guard does.
    pub fn into_parts(self) -> (PathBuf, PickedGuard) {
        (self.path, self.guard)
    }
}

/// Keeps a phone's copy of a picked file until it is dropped.
#[derive(Debug)]
pub struct PickedGuard(Option<PathBuf>);

impl PickedGuard {
    /// A guard that keeps no copy (a computer's own file).
    pub fn none() -> Self {
        Self(None)
    }
}

impl Drop for PickedGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Where a save goes: write the file at [`Self::path`], then [`Self::finish`].
#[derive(Debug)]
pub struct SaveTarget {
    path: PathBuf,
    name: Option<String>,
    #[cfg(target_os = "android")]
    phone: Option<phone::Document>,
    /// On a phone: the file goes to Android's share sheet instead of a document.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    share: bool,
}

impl SaveTarget {
    /// Where the command writes the file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The saved file's name as the player sees it.
    pub fn name(&self) -> Option<String> {
        self.name.clone().or_else(|| {
            self.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
    }

    /// Puts the written file where the player chose: nothing more on a computer, the
    /// copy into the chosen document on a phone. The file's name, as the player sees it.
    pub async fn finish(self) -> Result<Option<String>, FileProblem> {
        #[cfg(target_os = "android")]
        {
            let mut me = self;
            if me.share {
                let path = me.path.clone();
                let name = me.name();
                tauri::async_runtime::spawn_blocking(move || phone::share(&path))
                    .await
                    .map_err(|_| FileProblem::Failed)??;
                // The copy stays for the app it went to; the next share or start sweeps it.
                me.share = false;
                return Ok(name);
            }
            if let Some(document) = me.phone.take() {
                let name = me.name();
                let path = me.path.clone();
                tauri::async_runtime::spawn_blocking(move || document.fill(&path))
                    .await
                    .map_err(|_| FileProblem::Failed)??;
                return Ok(name);
            }
            Ok(me.name())
        }
        #[cfg(not(target_os = "android"))]
        Ok(self.name())
    }
}

#[cfg(target_os = "android")]
impl Drop for SaveTarget {
    fn drop(&mut self) {
        // A save not finished: the cache's file goes, and so does the document left empty.
        if let Some(document) = self.phone.take() {
            let path = self.path.clone();
            std::thread::spawn(move || document.forget(&path));
        } else if self.share
            && let Some(dir) = self.path.parent()
        {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// The system's dialog for one file to open; `Ok(None)` when the player closed it. On a
/// phone a file larger than `limit` bytes is refused before it is copied whole.
pub async fn pick_file<R: Runtime>(
    app: &AppHandle<R>,
    title: String,
    filter: Filter,
    limit: u64,
) -> Result<Option<Picked>, FileProblem> {
    #[cfg(target_os = "android")]
    {
        let _ = app;
        let path = tauri::async_runtime::spawn_blocking(move || phone::pick(&title, filter, limit))
            .await
            .map_err(|_| FileProblem::Failed)??;
        Ok(path.map(|path| {
            let copy = path.parent().map(Path::to_path_buf);
            Picked {
                path,
                guard: PickedGuard(copy),
            }
        }))
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_dialog::DialogExt;
        let _ = limit;
        let handle = app.clone();
        let picked = tauri::async_runtime::spawn_blocking(move || {
            handle
                .dialog()
                .file()
                .set_title(title)
                .add_filter(filter.name, filter.extensions)
                .blocking_pick_file()
        })
        .await
        .map_err(|_| FileProblem::Failed)?;
        Ok(picked.and_then(|p| p.into_path().ok()).map(|path| Picked {
            path,
            guard: PickedGuard(None),
        }))
    }
}

/// The system's dialog for where to save `file_name`; `Ok(None)` when the player closed
/// it.
pub async fn save_file<R: Runtime>(
    app: &AppHandle<R>,
    title: String,
    file_name: String,
    filter: Filter,
) -> Result<Option<SaveTarget>, FileProblem> {
    #[cfg(target_os = "android")]
    {
        let _ = app;
        let chosen =
            tauri::async_runtime::spawn_blocking(move || phone::save(&title, &file_name, filter))
                .await
                .map_err(|_| FileProblem::Failed)??;
        Ok(chosen.map(|(document, path, name)| SaveTarget {
            path,
            name: Some(name),
            phone: Some(document),
            share: false,
        }))
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_dialog::DialogExt;
        let handle = app.clone();
        let target = tauri::async_runtime::spawn_blocking(move || {
            handle
                .dialog()
                .file()
                .set_title(title)
                .set_file_name(file_name)
                .add_filter(filter.name, filter.extensions)
                .blocking_save_file()
        })
        .await
        .map_err(|_| FileProblem::Failed)?;
        let Some(target) = target else {
            return Ok(None);
        };
        // A computer's dialog gives a path; anything else cannot be written.
        let path = target.into_path().map_err(|_| FileProblem::Unreadable)?;
        Ok(Some(SaveTarget {
            path,
            name: None,
            share: false,
        }))
    }
}

/// A save, or on a phone with `share` Android's share sheet: the command writes the file
/// as for a save, and [`SaveTarget::finish`] shares it. A computer has no share sheet:
/// `share` there is refused.
pub async fn save_or_share<R: Runtime>(
    app: &AppHandle<R>,
    title: String,
    file_name: String,
    filter: Filter,
    share: bool,
) -> Result<Option<SaveTarget>, FileProblem> {
    if !share {
        return save_file(app, title, file_name, filter).await;
    }
    #[cfg(target_os = "android")]
    {
        let (path, name) =
            tauri::async_runtime::spawn_blocking(move || phone::share_place(&file_name))
                .await
                .map_err(|_| FileProblem::Failed)??;
        Ok(Some(SaveTarget {
            path,
            name: Some(name),
            phone: None,
            share: true,
        }))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (title, file_name, filter);
        Err(FileProblem::Failed)
    }
}

/// Shares a few words through Android's share sheet (an invite to a friend).
#[cfg(target_os = "android")]
pub fn share_text(text: &str) -> Result<(), FileProblem> {
    phone::share_text(text)
}

/// Shares a file the core already has open (a screenshot) through Android's share
/// sheet: a copy of it in the cache's `share` folder, read from the open file so the
/// launcher's check and the read are one. Refused on a computer.
pub async fn share_copy(source: std::fs::File, file_name: String) -> Result<(), FileProblem> {
    #[cfg(target_os = "android")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let path = shared_copy(source, &file_name)?;
            phone::share(&path)
        })
        .await
        .map_err(|_| FileProblem::Failed)?
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (source, file_name);
        Err(FileProblem::Failed)
    }
}

/// The open file copied into the cache's `share` folder; nothing left there on failure.
#[cfg(target_os = "android")]
fn shared_copy(mut source: std::fs::File, file_name: &str) -> Result<PathBuf, FileProblem> {
    let (path, _) = phone::share_place(file_name)?;
    let copied = std::fs::File::create(&path)
        .and_then(|mut out| std::io::copy(&mut source, &mut out).and_then(|_| out.sync_all()))
        .map_err(|e| {
            if e.raw_os_error() == Some(28) {
                FileProblem::NoSpace
            } else {
                FileProblem::Unreadable
            }
        });
    if let Err(problem) = copied {
        if let Some(dir) = path.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
        return Err(problem);
    }
    Ok(path)
}

/// A screenshot the core has open into the phone's Gallery, from a copy of the open
/// file; on Android 8 and 9 the share sheet instead. Whether it went to the Gallery.
/// Refused on a computer.
pub async fn to_gallery(source: std::fs::File, file_name: String) -> Result<bool, FileProblem> {
    #[cfg(target_os = "android")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let path = shared_copy(source, &file_name)?;
            match phone::gallery(&path, &file_name) {
                Ok(phone::ToGallery::Share) => phone::share(&path).map(|()| false),
                went => {
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::remove_dir_all(dir);
                    }
                    went.map(|_| true)
                }
            }
        })
        .await
        .map_err(|_| FileProblem::Failed)?
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (source, file_name);
        Err(FileProblem::Failed)
    }
}

/// A file's name from another app, as data only: no folder parts, no leading dots, no
/// control or direction characters, at most 120 characters and 240 bytes with its extension kept;
/// `file` when nothing is left. The Kotlin side cleans the same way
/// (`FilesPlugin.cleanName`).
pub fn clean_name(name: &str) -> String {
    const MAX: usize = 120;
    const MAX_BYTES: usize = 240;
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last
        .chars()
        .filter(|c| {
            !c.is_control()
                && !is_direction(*c)
                && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .collect();
    // Leading dots and blanks go together: ". .." would otherwise leave "..".
    let kept = kept
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim()
        .to_owned();
    // Characters and bytes both: a file system takes at most 255 bytes a name, which
    // fewer characters of a script with long ones already fill.
    let fits = |t: &str| t.chars().count() <= MAX && t.len() <= MAX_BYTES;
    let kept = if fits(&kept) {
        kept
    } else {
        let (stem, ext) = match kept.rsplit_once('.') {
            Some((stem, ext)) if !ext.is_empty() && ext.chars().count() <= 16 => {
                (stem, format!(".{ext}"))
            }
            _ => (kept.as_str(), String::new()),
        };
        let (mut chars, mut bytes) = (ext.chars().count(), ext.len());
        let stem: String = stem
            .chars()
            .take_while(|c| {
                chars += 1;
                bytes += c.len_utf8();
                chars <= MAX && bytes <= MAX_BYTES
            })
            .collect();
        format!("{stem}{ext}")
    };
    if kept.is_empty() {
        "file".to_owned()
    } else {
        kept
    }
}

/// Characters that turn the direction of text, which could make a name read otherwise.
fn is_direction(c: char) -> bool {
    matches!(
        c,
        '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    )
}

/// The media types a phone's dialog shows for a filter: pictures by their own types,
/// anything else as any file (archives' types differ from phone to phone, and the
/// command checks the content anyway).
pub fn media_types(filter: Filter) -> Vec<&'static str> {
    let mut types = filter
        .extensions
        .iter()
        .map(|ext| match ext.to_ascii_lowercase().as_str() {
            "png" | "apng" => Some("image/png"),
            "jpg" | "jpeg" => Some("image/jpeg"),
            "webp" => Some("image/webp"),
            "gif" => Some("image/gif"),
            "bmp" => Some("image/bmp"),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default();
    types.dedup();
    if types.is_empty() { vec!["*/*"] } else { types }
}

/// The media type a phone's dialog gives a saved file of `file_name`.
pub fn media_type_of(file_name: &str) -> &'static str {
    let ext = file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "zip" => "application/zip",
        "mrpack" => "application/x-modrinth-modpack+zip",
        "json" => "application/json",
        "jar" => "application/java-archive",
        _ => "application/octet-stream",
    }
}

/// The file another app opened in the launcher on a phone, once ([`crate::opened`]):
/// its copy and the guard that removes it. Never one on a computer.
pub fn take_opened() -> Option<Result<(PathBuf, PickedGuard), FileProblem>> {
    #[cfg(target_os = "android")]
    {
        phone::opened().map(|answer| {
            answer.map(|path| {
                let copy = path.parent().map(Path::to_path_buf);
                (path, PickedGuard(copy))
            })
        })
    }
    #[cfg(not(target_os = "android"))]
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_from_another_app_is_only_a_name() {
        assert_eq!(clean_name("../../x.jar"), "x.jar");
        assert_eq!(clean_name("..\\..\\mods\\evil.jar"), "evil.jar");
        assert_eq!(clean_name("pack.mrpack"), "pack.mrpack");
        assert_eq!(clean_name("..."), "file");
        assert_eq!(clean_name(""), "file");
        assert_eq!(clean_name("/"), "file");
        assert_eq!(clean_name(".hidden"), "hidden");
        // Dots and blanks before the name never leave a folder's name behind.
        assert_eq!(clean_name(". .."), "file");
        assert_eq!(clean_name(". ."), "file");
        assert_eq!(clean_name(" . . x.jar"), "x.jar");
        assert_eq!(clean_name("a\u{0}b\nc.zip"), "abc.zip");
        // A name that would read «gnp.exe» turned right to left stays as it is spelled.
        assert_eq!(clean_name("skin\u{202e}gnp.exe"), "skingnp.exe");
        assert_eq!(clean_name("a:b*c?.png"), "abc.png");
        assert_eq!(clean_name("Мир «Дом».zip"), "Мир «Дом».zip");
        let long = format!("{}.mrpack", "я".repeat(500));
        let cut = clean_name(&long);
        assert_eq!(cut.chars().count(), 120);
        assert!(cut.ends_with(".mrpack"));
        assert_eq!(clean_name(&"x".repeat(300)).chars().count(), 120);
        // Characters of three and four bytes: the name still fits a file system's 255.
        for wide in ["\u{65e5}", "\u{1f98a}"] {
            let cut = clean_name(&format!("{}.zip", wide.repeat(110)));
            assert!(cut.len() <= 240, "{}", cut.len());
            assert!(cut.ends_with(".zip"));
            assert!(cut.len() > 230);
        }
    }

    #[test]
    fn a_phone_dialog_shows_pictures_by_type_and_archives_as_any_file() {
        let pictures = Filter {
            name: "PNG, JPEG",
            extensions: &["png", "jpg", "jpeg"],
        };
        assert_eq!(media_types(pictures), vec!["image/png", "image/jpeg"]);
        let zip = Filter {
            name: "Zip",
            extensions: &["zip", "jar"],
        };
        assert_eq!(media_types(zip), vec!["*/*"]);
        let mixed = Filter {
            name: "x",
            extensions: &["png", "zip"],
        };
        assert_eq!(media_types(mixed), vec!["*/*"]);
        assert_eq!(
            media_type_of("a.mrpack"),
            "application/x-modrinth-modpack+zip"
        );
        assert_eq!(media_type_of("A.PNG"), "image/png");
        assert_eq!(media_type_of("noext"), "application/octet-stream");
    }

    #[test]
    fn a_picked_copy_goes_with_its_guard() {
        let dir = std::env::temp_dir().join(format!("picked-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.zip"), b"x").unwrap();
        let picked = Picked {
            path: dir.join("a.zip"),
            guard: PickedGuard(Some(dir.clone())),
        };
        let (path, guard) = picked.into_parts();
        assert!(path.is_file());
        drop(guard);
        assert!(!dir.exists());
    }
}

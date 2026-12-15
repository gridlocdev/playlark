//! What the app remembers for the page in its data folder: the music folder (`folder.json`, PRD §16.2) and the settings
//! (`settings.json`, §19), whose fields are the page's own.

use serde::Serialize;
use serde_json::{Value, json};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::files::{self, base_name, found};
use crate::paths::{Env, named};

/// The music folder as the page sees it (`NativeFolder` in the web app).
#[derive(Debug, Serialize)]
pub struct FolderInfo {
    path: String,
    name: String,
    /// The folder chosen last time is gone (a drive may be unplugged).
    pub missing: bool,
}

/// True when `folder` is there and is a folder. Not being allowed to look is an error.
pub fn folder_exists(folder: &Path) -> io::Result<bool> {
    Ok(found(std::fs::metadata(folder))?.is_some_and(|info| info.is_dir()))
}

pub fn folder_info(folder: &Path) -> io::Result<FolderInfo> {
    Ok(FolderInfo {
        path: folder.to_string_lossy().into_owned(),
        name: base_name(folder),
        missing: !folder_exists(folder)?,
    })
}

/// The folder to open at start: PLAYLARK_MUSIC when set (checks point it at fixtures), else the one remembered. None
/// when there is none or the file is damaged: the page asks.
pub fn start_folder(env: &Env, file: &Path) -> io::Result<Option<PathBuf>> {
    if let Some(folder) = named(env, "PLAYLARK_MUSIC") {
        return Ok(Some(folder));
    }
    let saved: Value =
        files::read_text(file)?.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    Ok(saved["folder"].as_str().map(PathBuf::from).filter(|folder| folder.is_absolute()))
}

pub fn save_folder(file: &Path, folder: &Path) -> io::Result<()> {
    files::write_json(file, &json!({ "folder": folder.to_string_lossy() }))
}

/// The page's settings are JSON of a few hundred bytes; anything far bigger isn't ours.
const MAX_SETTINGS: usize = 64 * 1024;

pub fn save_settings(file: &Path, text: &str) -> io::Result<()> {
    if text.len() > MAX_SETTINGS || serde_json::from_str::<Value>(text).is_err() {
        return Err(io::Error::new(ErrorKind::InvalidInput, "Those aren’t settings."));
    }
    files::write_atomic(file, text.as_bytes())
}

/// Light, dark, or None to follow the system.
pub fn theme(appearance: &str) -> Option<tauri::Theme> {
    match appearance {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    }
}

/// The appearance in the saved settings, for the window's own parts before the page has loaded.
pub fn saved_theme(file: &Path) -> Option<tauri::Theme> {
    theme(files::read_json(file)?["appearance"].as_str()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::temp_dir;

    #[test]
    fn remembers_the_folder_and_playlark_music_wins() {
        let temp = temp_dir();
        let file = temp.path().join("profile/folder.json");
        let start = |env: &Env| start_folder(env, &file).unwrap();
        assert_eq!(start(&Env::new()), None);
        // Absolute on every system.
        let folder = temp.path().join("Music");
        save_folder(&file, &folder).unwrap();
        assert_eq!(start(&Env::new()), Some(folder));
        let fixtures = temp.path().join("Fixtures");
        let env = Env::from([("PLAYLARK_MUSIC".into(), fixtures.to_string_lossy().into_owned())]);
        assert_eq!(start(&env), Some(fixtures));
        for damaged in ["{", "null", r#"{"folder":"relative"}"#, r#"{"folder":4}"#] {
            std::fs::write(&file, damaged).unwrap();
            assert_eq!(start(&Env::new()), None, "{damaged}");
        }
    }

    #[test]
    fn says_when_the_folder_is_gone() {
        let temp = temp_dir();
        assert!(!folder_info(temp.path()).unwrap().missing);
        let gone = folder_info(&temp.path().join("Unplugged/Music")).unwrap();
        assert_eq!((gone.name.as_str(), gone.missing), ("Music", true));
        assert!(!folder_exists(&temp.file("file", "")).unwrap());
    }

    #[test]
    fn keeps_settings_that_are_json_and_reads_the_appearance() {
        let temp = temp_dir();
        let file = temp.path().join("settings.json");
        assert_eq!(saved_theme(&file), None);
        save_settings(&file, r#"{"appearance":"dark"}"#).unwrap();
        assert_eq!(saved_theme(&file), Some(tauri::Theme::Dark));
        for bad in ["", "{", &format!("\"{}\"", "x".repeat(MAX_SETTINGS))] {
            assert!(save_settings(&file, bad).is_err());
        }
        assert_eq!(files::read_text(&file).unwrap().as_deref(), Some(r#"{"appearance":"dark"}"#));
        save_settings(&file, r#"{"appearance":"system"}"#).unwrap();
        assert_eq!(saved_theme(&file), None);
    }
}

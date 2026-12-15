//! Where the desktop app keeps its own files (PRD §16.2, §16.3).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The start of the name of each headless run's profile folder in the system's temporary folder.
pub const HEADLESS_PREFIX: &str = "playlark-headless-";
/// A run removes its own profile when it ends. One this old was left by a run that died.
const STALE: Duration = Duration::from_secs(60 * 60);

/// The environment variables the app reads, gathered once so tests can pass their own.
pub type Env = HashMap<String, String>;

/// `--headless` or PLAYLARK_HEADLESS=1, for automated checks: nothing is ever shown on the owner's screen.
pub fn is_headless(args: &[String], env: &Env) -> bool {
    args.iter().any(|a| a == "--headless") || env.get("PLAYLARK_HEADLESS").is_some_and(|v| v == "1")
}

#[derive(Debug, PartialEq)]
pub struct DataPaths {
    /// The settings, the folder choice, the libraries, the trash and the window's place.
    pub folder: PathBuf,
    /// The folder was made for this run, which removes it when it ends.
    pub temporary: bool,
}

/// The path in an environment variable, if it holds one.
pub fn named(env: &Env, name: &str) -> Option<PathBuf> {
    let path = env.get(name).filter(|path| !path.is_empty())?;
    Some(std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path)))
}

/// PLAYLARK_USER_DATA moves the app's own files, and a headless run without it gets a fresh folder from `make_temp`,
/// so a check never reads the owner's profile. `config` is the system's folder for app settings: `Playlark` inside it
/// is where the Electron versions kept theirs, and where the CLI looks.
pub fn data_paths(
    env: &Env,
    headless: bool,
    config: &Path,
    make_temp: impl FnOnce() -> PathBuf,
) -> DataPaths {
    match named(env, "PLAYLARK_USER_DATA") {
        Some(folder) => DataPaths { folder, temporary: false },
        None if headless => DataPaths { folder: make_temp(), temporary: true },
        None => DataPaths { folder: config.join("Playlark"), temporary: false },
    }
}

/// Removes earlier headless runs' profiles from `temp`: folders named for them that are over an hour old.
pub fn remove_stale_profiles(temp: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(temp) else { return };
    for entry in entries.flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(HEADLESS_PREFIX);
        // Not the target of a link: only a folder made here.
        let Ok(info) = entry.metadata() else { continue };
        let age = info.modified().ok().and_then(|made| now.duration_since(made).ok());
        if ours && info.is_dir() && age.is_some_and(|age| age > STALE) {
            // One that can't be removed is left for the next run.
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::temp_dir;

    fn env(vars: &[(&str, &str)]) -> Env {
        vars.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect()
    }

    #[test]
    fn headless_is_asked_for_by_a_flag_or_the_environment() {
        assert!(is_headless(&["playlark".into(), "--headless".into()], &env(&[])));
        assert!(is_headless(&[], &env(&[("PLAYLARK_HEADLESS", "1")])));
        assert!(!is_headless(&["playlark".into()], &env(&[("PLAYLARK_HEADLESS", "0")])));
    }

    #[test]
    fn moves_the_files_only_when_a_check_asks() {
        let temp = temp_dir();
        let (config, check) = (temp.path().join("config"), temp.path().join("check"));
        let made = temp.path().join("made");
        let paths =
            |vars: &[(&str, &str)], headless| data_paths(&env(vars), headless, &config, || made.clone());
        let own = DataPaths { folder: config.join("Playlark"), temporary: false };
        assert_eq!(paths(&[], false), own);
        assert_eq!(paths(&[("PLAYLARK_USER_DATA", "")], false), own);
        assert_eq!(paths(&[], true), DataPaths { folder: made.clone(), temporary: true });
        let asked = [("PLAYLARK_USER_DATA", check.to_str().unwrap())];
        assert_eq!(paths(&asked, true), DataPaths { folder: check.clone(), temporary: false });
    }

    #[test]
    fn removes_only_old_headless_profiles() {
        let temp = temp_dir();
        for name in ["playlark-headless-1", "someone-else"] {
            std::fs::create_dir(temp.path().join(name)).unwrap();
        }
        remove_stale_profiles(temp.path(), SystemTime::now());
        assert_eq!(temp.names("").len(), 2);
        remove_stale_profiles(temp.path(), SystemTime::now() + Duration::from_secs(2 * 60 * 60));
        assert_eq!(temp.names(""), ["someone-else"]);
        remove_stale_profiles(&temp.path().join("gone"), SystemTime::now());
    }
}

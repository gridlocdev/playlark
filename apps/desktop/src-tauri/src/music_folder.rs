//! The music folder on disk (PRD §3): listing its files and reaching one by its relative path, never outside it. The
//! same rules as `packages/core/src/library/files.ts` and `packages/node-files/src/musicFolder.ts`.

use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::files::{Code, Error, Result};

/// A file in the music folder, by its path relative to the folder with "/" between names.
#[derive(Debug, PartialEq, Serialize)]
pub struct LibraryFile {
    pub path: String,
    #[serde(flatten)]
    pub facts: Facts,
}

/// A file's size and modified time, in whole milliseconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
pub struct Facts {
    pub size: u64,
    pub mtime: i64,
}

impl Facts {
    pub fn of(info: &fs::Metadata) -> io::Result<Self> {
        Ok(Self { size: info.len(), mtime: rounded_ms(info.modified()?) })
    }
}

fn rounded_ms(time: SystemTime) -> i64 {
    let nanos = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i128::try_from(after.as_nanos()).unwrap_or(i128::MAX),
        Err(before) => -i128::try_from(before.duration().as_nanos()).unwrap_or(i128::MAX),
    };
    i64::try_from((nanos + 500_000).div_euclid(1_000_000)).unwrap_or_default()
}

/// Folders NAS systems and other OSes leave behind, never music.
const SKIPPED: [&str; 6] =
    ["@eaDir", "#recycle", "#snapshot", "$RECYCLE.BIN", "System Volume Information", "lost+found"];

/// True for a file or folder name the scan never goes into: hidden names and system folders.
fn is_skipped(name: &str) -> bool {
    name.starts_with('.') || SKIPPED.contains(&name)
}

fn name_and_extension(rel: &str) -> (String, String) {
    let name = rel.rsplit('/').next().unwrap_or(rel).to_lowercase();
    match name.rsplit_once('.') {
        Some((stem, extension)) => (stem.into(), extension.into()),
        None => (name, String::new()),
    }
}

fn is_shown(rel: &str) -> bool {
    !rel.split('/').any(is_skipped)
}

/// A music file the app reads.
pub fn is_music(rel: &str) -> bool {
    let (_, extension) = name_and_extension(rel);
    is_shown(rel)
        && matches!(
            extension.as_str(),
            "mp3" | "flac" | "m4a" | "mp4" | "aac" | "ogg" | "oga" | "opus" | "wav" | "wave"
        )
}

/// A folder image used as a cover (PRD §4.6).
fn is_cover(rel: &str) -> bool {
    let (stem, extension) = name_and_extension(rel);
    is_shown(rel)
        && matches!(stem.as_str(), "cover" | "folder" | "front" | "album")
        && matches!(extension.as_str(), "jpg" | "jpeg" | "png")
}

/// A playlist (PRD §9.1), anywhere in the folder.
pub fn is_playlist(rel: &str) -> bool {
    is_shown(rel) && matches!(name_and_extension(rel).1.as_str(), "m3u8" | "m3u")
}

/// Every file a listing hands the page, and the only ones the page may read.
pub fn is_library(rel: &str) -> bool {
    is_music(rel) || is_cover(rel) || is_playlist(rel)
}

/// How many files are looked at side by side: a folder on a network drive answers each question slowly.
const LOOKERS: usize = 8;

/// Every file of the library under `root`. Symlinked folders aren't followed (no loops), and linked files are listed
/// only when they lead to a file inside the folder, the only ones `resolve_inside` gives.
pub fn list(root: &Path) -> io::Result<Vec<LibraryFile>> {
    let real_root = fs::canonicalize(root)?;
    let mut found = Vec::new();
    walk(root, "", &mut found)?;
    let share = found.len().div_ceil(LOOKERS).max(1);
    let mut files: Vec<LibraryFile> = std::thread::scope(|scope| {
        let lookers: Vec<_> = found
            .chunks(share)
            .map(|part| {
                let real_root = &real_root;
                scope.spawn(move || part.iter().filter_map(|f| look(real_root, f)).collect::<Vec<_>>())
            })
            .collect();
        lookers.into_iter().flat_map(|looker| looker.join().unwrap_or_default()).collect()
    });
    // The order of JavaScript strings, which the server and the CLI list in.
    files.sort_by(|a, b| a.path.encode_utf16().cmp(b.path.encode_utf16()));
    Ok(files)
}

struct Found {
    file: PathBuf,
    rel: String,
    link: bool,
}

fn walk(folder: &Path, rel: &str, found: &mut Vec<Found>) -> io::Result<()> {
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if is_skipped(&name) {
            continue;
        }
        let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        if kind.is_dir() {
            // A folder that can't be read is left out; only the music folder itself must be readable.
            let _ = walk(&entry.path(), &path, found);
        } else if (kind.is_file() || kind.is_symlink()) && is_library(&path) {
            found.push(Found { file: entry.path(), rel: path, link: kind.is_symlink() });
        }
    }
    Ok(())
}

/// A broken link, a link out of the folder, or a file removed meanwhile isn't music here.
fn look(real_root: &Path, found: &Found) -> Option<LibraryFile> {
    if found.link && !fs::canonicalize(&found.file).ok()?.starts_with(real_root) {
        return None;
    }
    let info = fs::metadata(&found.file).ok().filter(fs::Metadata::is_file)?;
    Some(LibraryFile { path: found.rel.clone(), facts: Facts::of(&info).ok()? })
}

/// True when every part of `rel` is a plain name, so joining it to a folder can't climb out.
pub fn is_plain(rel: &str) -> bool {
    !rel.contains(['\0', '\\']) && rel.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// The absolute path of `rel` inside `root`. Refuses `..`, absolute paths, and links that lead outside the folder, so a
/// request for a song can never read any other file.
pub fn resolve_inside(root: &Path, rel: &str) -> Result<PathBuf> {
    let outside = || Error::new(Code::Outside, "That path is outside the music folder.");
    if !is_plain(rel) {
        return Err(outside());
    }
    let real_root = fs::canonicalize(root)?;
    let real = fs::canonicalize(real_root.join(rel))
        .map_err(|_| Error::new(Code::NotFound, "That file is not in the music folder."))?;
    if real == real_root || !real.starts_with(&real_root) {
        return Err(outside());
    }
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempDir, temp_dir};
    use std::time::Duration;

    fn folder() -> TempDir {
        let temp = temp_dir();
        temp.file("Music/Artist/Album/01 Song.mp3", "abcdefghij");
        for other in ["cover.jpg", "notes.txt", "photo.jpg"] {
            temp.file(&format!("Music/Artist/Album/{other}"), "x");
        }
        temp.file("Music/.hidden/secret.mp3", "x");
        temp.file("Music/@eaDir/thumb.mp3", "x");
        temp.file("Music/Loose.flac", "");
        temp.file("Music/Mix.M3U8", "");
        temp.file("outside/elsewhere.mp3", "x");
        temp
    }

    #[test]
    fn lists_music_covers_and_playlists_and_skips_hidden_ones() {
        let temp = folder();
        let files = list(&temp.path().join("Music")).unwrap();
        let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["Artist/Album/01 Song.mp3", "Artist/Album/cover.jpg", "Loose.flac", "Mix.M3U8"]);
        assert_eq!(files[0].facts.size, 10);
        assert!(list(&temp.path().join("Gone")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn follows_links_only_to_files_inside_the_folder() {
        use std::os::unix::fs::symlink;
        let temp = folder();
        let music = temp.path().join("Music");
        symlink(temp.path().join("outside"), music.join("Linked")).unwrap();
        symlink(temp.path().join("outside/elsewhere.mp3"), music.join("out.mp3")).unwrap();
        symlink("Loose.flac", music.join("in.flac")).unwrap();
        symlink("nowhere", music.join("broken.mp3")).unwrap();
        let names: Vec<_> = list(&music).unwrap().into_iter().map(|f| f.path).collect();
        assert_eq!(names.len(), 5);
        assert!(names.contains(&"in.flac".into()));
        for out in ["Linked/elsewhere.mp3", "out.mp3"] {
            assert_eq!(resolve_inside(&music, out).unwrap_err().code, Code::Outside);
        }
        assert!(resolve_inside(&music, "in.flac").unwrap().ends_with("Loose.flac"));
    }

    #[test]
    fn refuses_paths_that_leave_the_folder() {
        let temp = folder();
        let music = temp.path().join("Music");
        for bad in
            ["../outside/elsewhere.mp3", "Artist/../../x.mp3", "/etc/passwd", "a\\b", "", "a//b", "a\0"]
        {
            assert_eq!(resolve_inside(&music, bad).unwrap_err().code, Code::Outside, "{bad}");
        }
        assert_eq!(resolve_inside(&music, "Gone.mp3").unwrap_err().code, Code::NotFound);
    }

    #[test]
    fn knows_the_files_the_page_may_read() {
        for yes in ["a.MP3", "x/b.opus", "Cover.JPG", "x/front.png", "l.m3u"] {
            assert!(is_library(yes), "{yes}");
        }
        for no in ["a.txt", "photo.jpg", "mp3", ".a.mp3", "#recycle/a.mp3", "cover", "a.mp3/b"] {
            assert!(!is_library(no), "{no}");
        }
    }

    #[test]
    fn rounds_times_to_the_nearest_millisecond_as_the_index_has_them() {
        let at = |nanos| rounded_ms(UNIX_EPOCH + Duration::from_nanos(nanos));
        assert_eq!((at(1_499_999), at(1_500_000)), (1, 2));
        assert_eq!(rounded_ms(UNIX_EPOCH - Duration::from_millis(5)), -5);
    }
}

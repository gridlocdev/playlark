//! Writing playlists in the music folder (PRD §9.1, §9.3), by the rules of `packages/node-files/src/playlistFiles.ts`.
//! Every write carries the version the page last read and happens under the playlist's lock file, so nothing written
//! elsewhere is overwritten without the user's choice. Deleting moves the file to the trash in the app's data folder.

use chrono::{Days, NaiveDate};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::files::{self, Code, Error, Result, base_name, found};
use crate::music_folder::{is_plain, is_playlist};

/// Trash older than this many days is deleted on start (PRD §11.4).
const TRASH_DAYS: u64 = 30;

/// True when something is there, a link that leads nowhere included.
fn exists(file: &Path) -> io::Result<bool> {
    Ok(found(fs::symlink_metadata(file))?.is_some())
}

/// Where `rel` is, or would be, inside `root`: the folders that exist on the way must really be inside the folder, links
/// included, and so must the file a link at `rel` points at.
fn target(root: &Path, rel: &str) -> Result<PathBuf> {
    let outside = || Error::new(Code::Outside, "That is not a playlist in the music folder.");
    if !is_playlist(rel) || !is_plain(rel) {
        return Err(outside());
    }
    let real_root = fs::canonicalize(root)?;
    let mut at = real_root.clone();
    let mut parts = rel.split('/');
    while let Some(part) = parts.next() {
        let next = at.join(part);
        if !exists(&next)? {
            return Ok(parts.fold(next, |path, part| path.join(part)));
        }
        at = fs::canonicalize(&next).unwrap_or(next);
        if at == real_root || !at.starts_with(&real_root) {
            return Err(outside());
        }
    }
    Ok(at)
}

fn version_on_disk(file: &Path) -> io::Result<Option<String>> {
    Ok(found(fs::read(file))?.map(|bytes| files::version_of(&bytes)))
}

fn check_base(rel: &str, found: Option<&str>, base: Option<&str>) -> Result<()> {
    let name = base_name(Path::new(rel));
    match (found, base) {
        (Some(_), None) => Err(Error::new(Code::Exists, format!("“{name}” already exists."))),
        (None, Some(_)) => Err(deleted(&name)),
        (Some(now), Some(then)) if now != then => {
            Err(Error::new(Code::Changed, format!("“{name}” changed somewhere else.")))
        }
        _ => Ok(()),
    }
}

fn deleted(name: &str) -> Error {
    Error::new(Code::Deleted, format!("“{name}” was deleted somewhere else."))
}

fn make_parent(file: &Path) -> io::Result<()> {
    file.parent().map_or(Ok(()), fs::create_dir_all)
}

/// Writes `bytes` to the playlist at `rel` if it is still at version `base` (None: only if there is no file yet). Gives
/// the new version.
pub fn write(root: &Path, rel: &str, bytes: &[u8], base: Option<&str>) -> Result<String> {
    let file = target(root, rel)?;
    make_parent(&file)?;
    files::with_lock(&file, || {
        check_base(rel, version_on_disk(&file)?.as_deref(), base)?;
        files::write_atomic(&file, bytes)?;
        Ok(files::version_of(bytes))
    })
}

/// Renames the playlist at `from` to `to`, which must not exist yet.
pub fn rename(root: &Path, from: &str, to: &str) -> Result<String> {
    let source = target(root, from)?;
    // The name as typed: on a disk that ignores case, "mix.m3u8" → "Mix.m3u8" finds the same file.
    let name = base_name(Path::new(to));
    let goal = target(root, to)?.with_file_name(&name);
    files::with_lock(&source, || {
        let version = version_on_disk(&source)?.ok_or_else(|| deleted(&base_name(Path::new(from))))?;
        if !same_file(&source, &goal) && exists(&goal)? {
            return Err(Error::new(Code::Exists, format!("“{name}” already exists.")));
        }
        make_parent(&goal)?;
        files::rename(&source, &goal)?;
        Ok(version)
    })
}

#[cfg(unix)]
fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |file: &Path| fs::metadata(file).ok().map(|info| (info.dev(), info.ino()));
    id(a).is_some() && id(a) == id(b)
}

#[cfg(not(unix))]
fn same_file(a: &Path, b: &Path) -> bool {
    let real = |file: &Path| fs::canonicalize(file).ok();
    real(a).is_some() && real(a) == real(b)
}

/// `trash/<YYYY-MM-DD>/<rel>`, with " 2", " 3"… before the extension when taken.
pub fn trash_path(data: &Path, rel: &str, today: NaiveDate) -> io::Result<PathBuf> {
    let base = data.join("trash").join(today.to_string()).join(rel);
    let name = |file: &Path| base_name(file.file_stem().unwrap_or_default().as_ref());
    let mut candidate = base.clone();
    let mut n = 2;
    while exists(&candidate)? {
        let mut next = format!("{} {n}", name(&base));
        if let Some(extension) = base.extension() {
            next = format!("{next}.{}", extension.to_string_lossy());
        }
        candidate = base.with_file_name(next);
        n += 1;
    }
    Ok(candidate)
}

/// Moves the playlist at `rel` to the trash if it is still at version `base`, which it gives back for Undo.
pub fn trash(root: &Path, rel: &str, base: &str, data: &Path, today: NaiveDate) -> Result<String> {
    let file = target(root, rel)?;
    if !file.parent().is_some_and(Path::exists) {
        return Err(deleted(&base_name(Path::new(rel))));
    }
    files::with_lock(&file, || {
        check_base(rel, version_on_disk(&file)?.as_deref(), Some(base))?;
        files::move_file(&file, &trash_path(data, rel, today)?)?;
        Ok(base.to_string())
    })
}

/// Deletes the dated trash folders that are too old.
pub fn empty_old_trash(data: &Path, today: NaiveDate) -> io::Result<()> {
    let Some(entries) = found(fs::read_dir(data.join("trash")))? else { return Ok(()) };
    let cutoff = today - Days::new(TRASH_DAYS);
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let day = NaiveDate::parse_from_str(&name, "%Y-%m-%d").ok();
        if day.is_some_and(|day| day < cutoff && day.to_string() == name) {
            found(fs::remove_dir_all(entry.path()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::version_of;
    use crate::testing::{TempDir, temp_dir};

    const MIX: &str = "Playlists/Mix.m3u8";

    fn music() -> (TempDir, PathBuf) {
        let temp = temp_dir();
        let root = temp.path().join("Music");
        fs::create_dir(&root).unwrap();
        (temp, root)
    }

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn code<T>(result: Result<T>) -> Option<Code> {
        result.err().map(|e| e.code)
    }

    #[test]
    fn creates_a_playlist_and_its_folder_then_saves_only_over_the_version_it_read() {
        let (temp, root) = music();
        let first = write(&root, MIX, b"#EXTM3U\n", None).unwrap();
        assert_eq!(first, version_of(b"#EXTM3U\n"));
        let second = write(&root, MIX, b"#EXTM3U\na.mp3\n", Some(&first)).unwrap();
        assert_eq!(code(write(&root, MIX, b"x", Some(&first))), Some(Code::Changed));
        assert_eq!(code(write(&root, MIX, b"x", None)), Some(Code::Exists));
        assert_eq!(code(write(&root, "Playlists/Gone.m3u8", b"x", Some(&second))), Some(Code::Deleted));
        assert_eq!(fs::read(root.join(MIX)).unwrap(), b"#EXTM3U\na.mp3\n");
        assert_eq!(temp.names("Music/Playlists"), ["Mix.m3u8"]);
    }

    #[test]
    fn never_writes_anything_but_a_playlist_inside_the_folder() {
        let (temp, root) = music();
        fs::create_dir(temp.path().join("outside")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(temp.path().join("outside"), root.join("Away")).unwrap();
        for rel in ["song.mp3", "../x.m3u8", "/x.m3u8", "a/../x.m3u8", "a\\x.m3u8", ".hidden.m3u8"] {
            assert_eq!(code(write(&root, rel, b"x", None)), Some(Code::Outside), "{rel}");
        }
        if cfg!(unix) {
            assert_eq!(code(write(&root, "Away/x.m3u8", b"x", None)), Some(Code::Outside));
        }
        assert!(temp.names("outside").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn saves_through_a_link_to_the_file_it_points_at_keeping_the_link() {
        let (_temp, root) = music();
        fs::write(root.join("real.m3u8"), "a").unwrap();
        std::os::unix::fs::symlink("real.m3u8", root.join("link.m3u8")).unwrap();
        write(&root, "link.m3u8", b"b", Some(&version_of(b"a"))).unwrap();
        assert_eq!(fs::read(root.join("real.m3u8")).unwrap(), b"b");
        assert!(fs::symlink_metadata(root.join("link.m3u8")).unwrap().is_symlink());
    }

    #[test]
    fn renames_even_when_only_the_case_changes_and_never_over_another_playlist() {
        let (temp, root) = music();
        fs::write(root.join("mix.m3u8"), "a").unwrap();
        fs::write(root.join("Other.m3u8"), "b").unwrap();
        assert_eq!(code(rename(&root, "mix.m3u8", "Other.m3u8")), Some(Code::Exists));
        assert_eq!(rename(&root, "mix.m3u8", "Mix.m3u8").unwrap(), version_of(b"a"));
        assert_eq!(temp.names("Music"), ["Mix.m3u8", "Other.m3u8"]);
        assert_eq!(code(rename(&root, "gone.m3u8", "x.m3u8")), Some(Code::Deleted));
    }

    #[test]
    fn moves_a_deleted_playlist_to_the_dated_trash_and_empties_old_trash() {
        let (temp, root) = music();
        let data = temp.path().join("data");
        let today = day(2026, 11, 19);
        for n in ["v1", "v2"] {
            temp.file("Music/Playlists/Mix.m3u8", n);
            assert_eq!(code(trash(&root, MIX, "nope", &data, today)), Some(Code::Changed));
            trash(&root, MIX, &version_of(n.as_bytes()), &data, today).unwrap();
        }
        assert_eq!(code(trash(&root, "No/Such.m3u8", "v", &data, today)), Some(Code::Deleted));
        assert_eq!(temp.names("data/trash/2026-11-19/Playlists"), ["Mix 2.m3u8", "Mix.m3u8"]);
        assert_eq!(fs::read(data.join("trash/2026-11-19/Playlists/Mix 2.m3u8")).unwrap(), b"v2");
        assert!(temp.names("Music/Playlists").is_empty());
        fs::create_dir(data.join("trash/2026-10-01")).unwrap();
        fs::create_dir(data.join("trash/mine")).unwrap();
        empty_old_trash(&data, today).unwrap();
        assert_eq!(temp.names("data/trash"), ["2026-11-19", "mine"]);
        empty_old_trash(&data, day(2026, 12, 20)).unwrap();
        assert_eq!(temp.names("data/trash"), ["mine"]);
        empty_old_trash(temp.path(), today).unwrap();
    }
}

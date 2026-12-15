//! Putting a song with new tags in the old one's place (PRD §11.3). The page writes the tags and checks the result
//! (`rewriteTags` in `packages/core`); this side swaps the files by the rules of `packages/node-files/src/songFiles.ts`.
//! A file changed since the page read it is left.

use chrono::NaiveDate;
use std::fs;
use std::path::Path;

use crate::files::{self, Code, Error, Result, base_name};
use crate::music_folder::{Facts, is_music, resolve_inside};
use crate::playlists::trash_path;

fn facts(file: &Path) -> Result<Facts> {
    Ok(Facts::of(&fs::metadata(file)?)?)
}

/// Checks that the song at `rel` still has the size and time `expected`, and replaces it with `bytes`, if given: they go
/// to a temporary file beside it and are read back, the original goes to the trash in `data`, and the new one takes
/// its name. Gives the song's facts afterwards.
pub fn replace(
    root: &Path,
    rel: &str,
    bytes: Option<&[u8]>,
    expected: Facts,
    data: &Path,
    today: NaiveDate,
) -> Result<Facts> {
    let file = resolve_inside(root, rel)?;
    if !is_music(rel) {
        return Err(Error::new(Code::NotFound, "That is not a music file."));
    }
    let name = base_name(Path::new(rel));
    files::with_lock(&file, || {
        let unchanged = || {
            if facts(&file)? == expected {
                return Ok(());
            }
            let message = format!("{name} changed somewhere else. Close Song Info and try again.");
            Err(Error::new(Code::Changed, message))
        };
        unchanged()?;
        let Some(bytes) = bytes else { return Ok(expected) };
        let temp = files::temp_beside(&file);
        let swapped = (|| {
            files::write_new(&temp, bytes)?;
            if fs::read(&temp)? != bytes {
                return Err(Error::new(
                    Code::Failed,
                    "the check after writing failed. The file wasn’t changed.",
                ));
            }
            unchanged()?;
            let trashed = trash_path(data, rel, today)?;
            files::move_file(&file, &trashed)?;
            if let Err(e) = files::rename(&temp, &file) {
                files::move_file(&trashed, &file)?;
                return Err(e.into());
            }
            Ok(())
        })();
        if swapped.is_err() {
            let _ = fs::remove_file(&temp);
        }
        swapped?;
        if let Some(folder) = file.parent() {
            files::sync_folder(folder)?;
        }
        facts(&file)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TempDir, temp_dir};
    use std::path::PathBuf;

    const SONG: &str = "Album/02 Salt Air.flac";

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 19).unwrap()
    }

    fn song() -> (TempDir, PathBuf, PathBuf) {
        let temp = temp_dir();
        let file = temp.file("Music/Album/02 Salt Air.flac", "old");
        let root = temp.path().join("Music");
        (temp, root, file)
    }

    #[test]
    fn puts_the_new_file_in_place_and_the_original_in_the_trash() {
        let (temp, root, file) = song();
        let data = temp.path().join("data");
        let before = facts(&file).unwrap();
        assert_eq!(replace(&root, SONG, None, before, &data, today()).unwrap(), before);
        let after = replace(&root, SONG, Some(b"newer"), before, &data, today()).unwrap();
        assert_eq!(after, facts(&file).unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"newer");
        replace(&root, SONG, Some(b"newest"), after, &data, today()).unwrap();
        let trash = "data/trash/2026-11-19/Album";
        assert_eq!(temp.names(trash), ["02 Salt Air 2.flac", "02 Salt Air.flac"]);
        assert_eq!(fs::read(temp.path().join(trash).join("02 Salt Air.flac")).unwrap(), b"old");
        assert_eq!(temp.names("Music/Album"), ["02 Salt Air.flac"]);
    }

    #[test]
    fn leaves_a_file_that_changed_since_it_was_read() {
        let (temp, root, file) = song();
        let before = Facts { size: 3, mtime: 1 };
        let refused = replace(&root, SONG, Some(b"new"), before, temp.path(), today()).unwrap_err();
        assert_eq!(refused.code, Code::Changed);
        assert_eq!(
            refused.message,
            "02 Salt Air.flac changed somewhere else. Close Song Info and try again."
        );
        assert_eq!(fs::read(&file).unwrap(), b"old");
        assert_eq!(temp.names("Music/Album"), ["02 Salt Air.flac"]);
    }

    #[test]
    fn replaces_only_music_inside_the_folder() {
        let (temp, root, _) = song();
        temp.file("Music/notes.txt", "x");
        temp.file("Music/Mix.m3u8", "x");
        temp.file("out.flac", "x");
        let code = |rel: &str| {
            let now = Facts { size: 1, mtime: 0 };
            replace(&root, rel, Some(b"new"), now, temp.path(), today()).unwrap_err().code
        };
        assert_eq!(code("../out.flac"), Code::Outside);
        assert_eq!(code("notes.txt"), Code::NotFound);
        assert_eq!(code("Mix.m3u8"), Code::NotFound);
        assert_eq!(code("New.flac"), Code::NotFound);
    }
}

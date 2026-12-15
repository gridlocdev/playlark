//! What the app keeps about a music folder (PRD §3.2, §10.1, §16.2): `libraries/<key>/` in its data folder holds the
//! library index, the covers, the queue and the stats. The CLI finds and writes the same one, by the same rules
//! (`packages/node-files/src/{libraries,indexFolder}.ts`). Never in the music folder.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::files::{self, Code, Error, Result, found};
use crate::stats;

/// How many folders keep their index.
const KEPT: usize = 3;

/// Where the index of the music folder `folder` is kept. A link to a folder shares the folder's.
pub fn library_dir(data: &Path, folder: &Path) -> io::Result<PathBuf> {
    let real = match found(fs::canonicalize(folder))? {
        Some(real) => real,
        None => std::path::absolute(folder)?,
    };
    let key = files::version_of(real.to_string_lossy().as_bytes());
    Ok(data.join("libraries").join(&key[..16]))
}

/// A folder opened so its time can be set. Windows opens one only when asked to (FILE_FLAG_BACKUP_SEMANTICS).
fn folder_handle(dir: &Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        return File::options().write(true).custom_flags(0x0200_0000).open(dir);
    }
    #[cfg(not(windows))]
    File::open(dir)
}

/// Marks `folder`'s index as used now, and deletes those of all but the few folders used last.
pub fn use_library(data: &Path, folder: &Path, now: SystemTime) -> io::Result<IndexFolder> {
    let dir = library_dir(data, folder)?;
    fs::create_dir_all(&dir)?;
    folder_handle(&dir)?.set_modified(now)?;
    let mut others = Vec::new();
    for entry in fs::read_dir(data.join("libraries"))? {
        let entry = entry?;
        if entry.file_type()?.is_dir() && entry.path() != dir {
            others.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    others.sort_by_key(|(used, _)| std::cmp::Reverse(*used));
    for (_, old) in others.iter().skip(KEPT - 1) {
        found(fs::remove_dir_all(old))?;
    }
    Ok(IndexFolder::new(dir))
}

const INDEX: &str = "library.json";
const QUEUE: &str = "queue.json";
const STATS: &str = "stats.json";

/// The pictures a cover can be, and the extension each is stored with.
const PICTURES: [(&str, &str); 4] =
    [("image/jpeg", "jpg"), ("image/png", "png"), ("image/gif", "gif"), ("image/webp", "webp")];

fn is_cover_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone)]
pub struct IndexFolder {
    dir: PathBuf,
}

impl IndexFolder {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn load(&self) -> io::Result<Option<String>> {
        files::read_text(&self.dir.join(INDEX))
    }

    pub fn save(&self, text: &str) -> io::Result<()> {
        files::write_atomic(&self.dir.join(INDEX), text.as_bytes())
    }

    pub fn load_queue(&self) -> io::Result<Option<String>> {
        files::read_text(&self.dir.join(QUEUE))
    }

    pub fn save_queue(&self, text: &str) -> io::Result<()> {
        files::write_atomic(&self.dir.join(QUEUE), text.as_bytes())
    }

    pub fn load_stats(&self) -> io::Result<Option<String>> {
        files::read_text(&self.dir.join(STATS))
    }

    /// Saves the favourites and play counts under the CLI's lock file, keeping the `added` times it wrote since this
    /// text was read. A file that can't be read is the user's data too: it is never written over.
    pub fn save_stats(&self, text: &str) -> Result<()> {
        let file = self.dir.join(STATS);
        files::with_lock(&file, || {
            let failed = |message: String| Error::new(Code::Failed, message);
            let mut mine = stats::parse(text)
                .ok_or_else(|| failed("That is not a stats file Playlark reads.".into()))?;
            if let Some(before) = files::read_text(&file)? {
                let on_disk = stats::parse(&before).ok_or_else(|| {
                    let name = file.display();
                    failed(format!("{name} can’t be read, so favourites and play counts were left alone."))
                })?;
                stats::keep_added_times(&mut mine, &on_disk);
            }
            Ok(files::write_atomic(&file, stats::write(&mine).as_bytes())?)
        })
    }

    fn covers(&self) -> PathBuf {
        self.dir.join("covers")
    }

    fn stored_covers(&self) -> io::Result<Vec<String>> {
        let Some(entries) = found(fs::read_dir(self.covers()))? else { return Ok(Vec::new()) };
        entries.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned())).collect()
    }

    /// Stores a cover once; one already there is left alone.
    pub fn save_cover(&self, id: &str, mime: &str, bytes: &[u8]) -> io::Result<()> {
        let extension = PICTURES.iter().find(|(m, _)| *m == mime).map(|(_, extension)| extension);
        let Some(extension) = extension.filter(|_| is_cover_id(id)) else {
            return Err(io::Error::new(ErrorKind::InvalidInput, "That is not a cover Playlark stores."));
        };
        let file = self.covers().join(format!("{id}.{extension}"));
        if file.exists() { Ok(()) } else { files::write_atomic(&file, bytes) }
    }

    /// The stored file for a cover, and its type.
    pub fn cover(&self, id: &str) -> Option<(PathBuf, &'static str)> {
        if !is_cover_id(id) {
            return None;
        }
        let stored = PICTURES.iter().map(|(mime, ext)| (self.covers().join(format!("{id}.{ext}")), *mime));
        stored.into_iter().find(|(file, _)| file.exists())
    }

    /// Deletes every stored cover not in `keep`.
    pub fn prune_covers(&self, keep: &HashSet<String>) -> io::Result<()> {
        for name in self.stored_covers()? {
            let id = name.split('.').next().unwrap_or_default();
            if is_cover_id(id) && !keep.contains(id) {
                found(fs::remove_file(self.covers().join(&name)))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::temp_dir;
    use std::time::Duration;

    #[test]
    fn saves_and_loads_each_file_and_starts_with_none() {
        let temp = temp_dir();
        let index = IndexFolder::new(temp.path().join("new"));
        assert_eq!(index.load().unwrap(), None);
        index.save(r#"{"format":1}"#).unwrap();
        assert_eq!(index.load().unwrap().as_deref(), Some(r#"{"format":1}"#));
        assert_eq!(index.load_queue().unwrap(), None);
        index.save_queue("q").unwrap();
        assert_eq!(index.load_queue().unwrap().as_deref(), Some("q"));
        assert_eq!(index.load_stats().unwrap(), None);
        index.save_stats(r#"{"format":1,"folders":{}}"#).unwrap();
        assert_eq!(index.load_stats().unwrap().as_deref(), Some(r#"{"format":1,"folders":{}}"#));
    }

    #[test]
    fn saves_stats_keeping_added_times_written_since_and_never_over_a_bad_file() {
        let temp = temp_dir();
        let index = IndexFolder::new(temp.path().into());
        // The CLI dated a new song after the app read the file; the app then saves a favourite.
        let file =
            temp.file(STATS, r#"{"format":1,"folders":{"/m":{"a.mp3":{"added":5},"b.mp3":{"added":7}}}}"#);
        let mine =
            r#"{"format":1,"folders":{"/m":{"a.mp3":{"favourite":true,"added":5},"b.mp3":{"plays":1}}}}"#;
        index.save_stats(mine).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            r#"{"format":1,"folders":{"/m":{"a.mp3":{"favourite":true,"added":5},"b.mp3":{"plays":1,"added":7}}}}"#
        );
        assert_eq!(temp.names(""), [STATS]);
        fs::write(&file, "not json").unwrap();
        let refused = index.save_stats(r#"{"format":1,"folders":{}}"#).unwrap_err();
        assert!(refused.message.contains("can’t be read"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "not json");
        assert!(index.save_stats("[]").unwrap_err().message.starts_with("That is not a stats file"));
    }

    #[test]
    fn stores_each_cover_once_finds_it_by_id_and_prunes_the_unused_ones() {
        let temp = temp_dir();
        let index = IndexFolder::new(temp.path().into());
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        index.save_cover(&a, "image/png", &[1]).unwrap();
        index.save_cover(&a, "image/png", &[1]).unwrap();
        index.save_cover(&b, "image/jpeg", &[2]).unwrap();
        assert_eq!(temp.names("covers"), [format!("{a}.png"), format!("{b}.jpg")]);
        assert_eq!(index.cover(&b).unwrap(), (temp.path().join(format!("covers/{b}.jpg")), "image/jpeg"));
        index.prune_covers(&HashSet::from([b.clone()])).unwrap();
        assert!(index.cover(&a).is_none() && index.cover(&b).is_some());
        assert!(index.cover("../x").is_none());
        assert!(index.save_cover("../x", "image/png", &[]).is_err());
        assert!(index.save_cover(&a, "text/html", &[]).is_err());
    }

    #[test]
    fn the_key_is_the_one_the_cli_uses() {
        let folder = Path::new("/nowhere/Music");
        let dir = library_dir(Path::new("/data"), folder).unwrap();
        assert_eq!(dir, Path::new("/data/libraries").join(&files::version_of(b"/nowhere/Music")[..16]));
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_and_a_link_to_it_share_one_index() {
        let temp = temp_dir();
        let (folder, link) = (temp.path().join("A"), temp.path().join("link"));
        fs::create_dir(&folder).unwrap();
        std::os::unix::fs::symlink(&folder, &link).unwrap();
        let at = |f: &Path| library_dir(temp.path(), f).unwrap();
        assert_eq!(at(&folder), at(&link));
        assert_ne!(at(&folder), at(temp.path()));
    }

    #[test]
    fn keeps_the_three_folders_used_last() {
        let temp = temp_dir();
        let data = temp.path().join("data");
        let start = SystemTime::now() - Duration::from_secs(3600);
        for (i, name) in (0u64..).zip(["A", "B", "C", "D"]) {
            let folder = temp.path().join(name);
            fs::create_dir(&folder).unwrap();
            use_library(&data, &folder, start + Duration::from_secs(60 * i)).unwrap();
        }
        assert_eq!(temp.names("data/libraries").len(), 3);
        assert!(!library_dir(&data, &temp.path().join("A")).unwrap().exists());
    }
}

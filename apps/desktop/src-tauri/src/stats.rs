//! Reading and writing `stats.json` as `packages/core/src/stats.ts` does (PRD §10.1): favourites, play counts and when
//! each song was added, by music folder and path.

use serde_json::{Map, Number, Value, json};

const FORMAT: u64 = 1;

pub struct SongStats {
    favourite: bool,
    plays: Number,
    last_played: Option<Number>,
    added: Option<Number>,
}

pub struct Folder {
    root: String,
    songs: Vec<(String, SongStats)>,
}

/// A time, or None for null or nothing. The outer None: something else is there.
fn time(value: &Value) -> Option<Option<Number>> {
    match value {
        Value::Null => Some(None),
        Value::Number(n) => Some(Some(n.clone())),
        _ => None,
    }
}

fn song_stats(value: &Value) -> Option<SongStats> {
    let fields = value.as_object()?;
    let field = |name| fields.get(name).unwrap_or(&Value::Null);
    let plays = match field("plays") {
        Value::Null => 0.into(),
        Value::Number(n) if n.as_f64().is_some_and(|n| n >= 0.0 && n.fract() == 0.0) => n.clone(),
        _ => return None,
    };
    Some(SongStats {
        favourite: field("favourite") == &Value::Bool(true),
        plays,
        last_played: time(field("lastPlayed"))?,
        added: time(field("added"))?,
    })
}

/// Every folder's stats, or None when the text isn't a stats file this version reads: the file is then left alone.
pub fn parse(text: &str) -> Option<Vec<Folder>> {
    let value: Value = serde_json::from_str(text).ok()?;
    if value["format"].as_u64() != Some(FORMAT) {
        return None;
    }
    let folders = value["folders"].as_object()?.iter().map(|(root, songs)| {
        let songs = songs.as_object()?.iter().map(|(path, song)| Some((path.clone(), song_stats(song)?)));
        Some(Folder { root: root.clone(), songs: songs.collect::<Option<_>>()? })
    });
    folders.collect()
}

/// The text of a `stats.json`. Songs with nothing to keep are left out.
pub fn write(folders: &[Folder]) -> String {
    let mut out = Map::new();
    for folder in folders {
        let mut kept = Map::new();
        for (path, song) in &folder.songs {
            let mut entry = Map::new();
            if song.favourite {
                entry.insert("favourite".into(), true.into());
            }
            if song.plays.as_f64() > Some(0.0) {
                entry.insert("plays".into(), song.plays.clone().into());
            }
            for (name, time) in [("lastPlayed", &song.last_played), ("added", &song.added)] {
                if let Some(time) = time {
                    entry.insert(name.into(), time.clone().into());
                }
            }
            if !entry.is_empty() {
                kept.insert(path.clone(), entry.into());
            }
        }
        out.insert(folder.root.clone(), kept.into());
    }
    json!({ "format": FORMAT, "folders": out }).to_string()
}

/// Takes the `added` times that only `on_disk` has: the CLI may have written them since the app read the file.
pub fn keep_added_times(mine: &mut [Folder], on_disk: &[Folder]) {
    for folder in mine {
        let Some(disk) = on_disk.iter().find(|d| d.root == folder.root) else { continue };
        let added: std::collections::HashMap<_, _> =
            disk.songs.iter().map(|(path, song)| (path, &song.added)).collect();
        for (path, song) in &mut folder.songs {
            if song.added.is_none()
                && let Some(time) = added.get(path)
            {
                song.added = (*time).clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_it_read_without_the_empty_songs() {
        let text = r#"{"format":1,"folders":{"/m":{"z.mp3":{"favourite":true,"plays":3,"lastPlayed":1700000000123,"added":1.5},"a.mp3":{"plays":0}}}}"#;
        let kept = r#"{"format":1,"folders":{"/m":{"z.mp3":{"favourite":true,"plays":3,"lastPlayed":1700000000123,"added":1.5}}}}"#;
        assert_eq!(write(&parse(text).unwrap()), kept);
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        for bad in [
            "",
            "null",
            r#"{"format":2,"folders":{}}"#,
            r#"{"format":1}"#,
            r#"{"format":1,"folders":{"/m":4}}"#,
            r#"{"format":1,"folders":{"/m":{"a":{"plays":-1}}}}"#,
            r#"{"format":1,"folders":{"/m":{"a":{"plays":1.5}}}}"#,
            r#"{"format":1,"folders":{"/m":{"a":{"added":"today"}}}}"#,
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }
}

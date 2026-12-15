//! The app's own address, `playlark://localhost/`: the page, the songs of the open folder at `/media/<path>`, with Range
//! requests, and covers at `/cover/<id>` (PRD §16.1). They share one origin, so the page reads a song as it would
//! from a server, and nothing else can.

use percent_encoding::percent_decode_str;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{AppHandle, Manager};

use crate::files::{Code, Error, Result};
use crate::index::IndexFolder;
use crate::music_folder::{is_library, resolve_inside};
use crate::{Desktop, lock};

pub const SCHEME: &str = "playlark";
const MEDIA: &str = "/media/";
const COVER: &str = "/cover/";

/// The page's own address, which the web view knows as `http://playlark.localhost/` on Windows.
pub fn page_url() -> tauri::Url {
    tauri::Url::parse(&format!("{SCHEME}://localhost/")).expect("a fixed address")
}

type Reply = Response<Vec<u8>>;

pub fn answer(app: &AppHandle, request: &Request<Vec<u8>>) -> Reply {
    let path = request.uri().path();
    let desktop = app.state::<Desktop>();
    if path.starts_with(MEDIA) {
        let folder = lock(&desktop.library).as_ref().map(|l| l.folder.clone());
        let range = request.headers().get(header::RANGE).and_then(|r| r.to_str().ok());
        return media(folder.as_deref(), path, range);
    }
    if let Some(id) = path.strip_prefix(COVER) {
        return cover(lock(&desktop.library).as_ref().map(|l| l.index.clone()).as_ref(), id);
    }
    page(app, if path == "/" { "/index.html" } else { path })
}

/// One of the page's own files. Tauri answers a name it doesn't have with index.html, so the names are checked first.
fn page(app: &AppHandle, path: &str) -> Reply {
    let files = app.asset_resolver();
    let name = path.trim_start_matches('/');
    let known = files.iter().any(|(file, _)| file.trim_start_matches('/') == name);
    let Some(file) = files.get(name.into()).filter(|_| known) else {
        return refuse(StatusCode::NOT_FOUND, "Not found");
    };
    reply(StatusCode::OK, &[(header::CONTENT_TYPE, file.mime_type)], file.bytes)
}

fn reply(status: StatusCode, headers: &[(header::HeaderName, String)], body: Vec<u8>) -> Reply {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    for (name, value) in headers {
        if let Ok(value) = value.parse() {
            response.headers_mut().insert(name, value);
        }
    }
    response
}

fn refuse(status: StatusCode, message: &str) -> Reply {
    reply(status, &[], message.into())
}

/// A stored cover. Its name is the hash of its bytes, so it never changes.
fn cover(index: Option<&IndexFolder>, id: &str) -> Reply {
    let found =
        index.and_then(|index| index.cover(id)).and_then(|(file, mime)| Some((fs::read(file).ok()?, mime)));
    let Some((bytes, mime)) = found else { return refuse(StatusCode::NOT_FOUND, "Not found") };
    let forever = "max-age=31536000, immutable".to_string();
    reply(StatusCode::OK, &[(header::CONTENT_TYPE, mime.into()), (header::CACHE_CONTROL, forever)], bytes)
}

/// The folder-relative path a `/media/…` address names, or None when it isn't valid text.
fn media_path(path: &str) -> Option<String> {
    let parts = path.strip_prefix(MEDIA)?.split('/');
    let decoded = parts.map(|part| percent_decode_str(part).decode_utf8().ok());
    Some(decoded.collect::<Option<Vec<_>>>()?.join("/"))
}

fn media(folder: Option<&Path>, path: &str, range: Option<&str>) -> Reply {
    let (Some(folder), Some(rel)) = (folder, media_path(path)) else {
        return refuse(StatusCode::NOT_FOUND, "Not found");
    };
    match find(folder, &rel).and_then(|(file, size)| Ok(send(&file, size, range)?)) {
        Ok(reply) => reply,
        Err(Error { code: Code::Outside, message }) => refuse(StatusCode::FORBIDDEN, &message),
        Err(Error { code: Code::NotFound, message }) => refuse(StatusCode::NOT_FOUND, &message),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, &e.message),
    }
}

fn find(folder: &Path, rel: &str) -> Result<(PathBuf, u64)> {
    let file = resolve_inside(folder, rel)?;
    let info = fs::metadata(&file)?;
    if !is_library(rel) || !info.is_file() {
        return Err(Error::new(Code::NotFound, "That is not a music file or a cover."));
    }
    Ok((file, info.len()))
}

/// What a `Range` header asks for, of a file of `size` bytes.
#[derive(Debug, PartialEq)]
enum Part {
    Whole,
    /// The first and the last byte, both included.
    Bytes(u64, u64),
    Unsatisfiable,
}

fn parse_range(header: Option<&str>, size: u64) -> Part {
    let Some((first, last)) =
        header.and_then(|h| h.trim().strip_prefix("bytes=")).and_then(|range| range.split_once('-'))
    else {
        return Part::Whole;
    };
    let number = |text: &str| match text {
        "" => Some(None),
        digits if digits.bytes().all(|b| b.is_ascii_digit()) => {
            Some(Some(digits.parse().unwrap_or(u64::MAX)))
        }
        _ => None,
    };
    match (number(first), number(last)) {
        (Some(None), Some(Some(0))) => Part::Unsatisfiable,
        (Some(None), Some(Some(_))) if size == 0 => Part::Whole,
        (Some(None), Some(Some(tail))) => Part::Bytes(size.saturating_sub(tail), size - 1),
        (Some(Some(start)), Some(end)) => {
            let end = end.unwrap_or(u64::MAX).min(size.saturating_sub(1));
            if start >= size || end < start { Part::Unsatisfiable } else { Part::Bytes(start, end) }
        }
        _ => Part::Whole,
    }
}

/// Answers with the part of the file asked for, reading nothing else of it.
fn send(file: &Path, size: u64, range: Option<&str>) -> std::io::Result<Reply> {
    let mut headers = vec![
        (header::CONTENT_TYPE, mime_type(file).to_string()),
        (header::ACCEPT_RANGES, "bytes".into()),
        (header::CACHE_CONTROL, "no-cache".into()),
    ];
    let (status, start, length) = match parse_range(range, size) {
        Part::Unsatisfiable => {
            headers.push((header::CONTENT_RANGE, format!("bytes */{size}")));
            (StatusCode::RANGE_NOT_SATISFIABLE, 0, 0)
        }
        Part::Whole => (StatusCode::OK, 0, size),
        Part::Bytes(start, end) => {
            headers.push((header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}")));
            (StatusCode::PARTIAL_CONTENT, start, end - start + 1)
        }
    };
    headers.push((header::CONTENT_LENGTH, length.to_string()));
    let mut body = Vec::new();
    if length > 0 {
        let mut open = File::open(file)?;
        open.seek(SeekFrom::Start(start))?;
        body.resize(usize::try_from(length).map_err(|_| std::io::ErrorKind::FileTooLarge)?, 0);
        // A file cut short meanwhile is an error, not a song that ends early.
        open.read_exact(&mut body)?;
    }
    Ok(reply(status, &headers, body))
}

/// The type of a file, by its extension.
fn mime_type(file: &Path) -> &'static str {
    let extension = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match extension.as_str() {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "m4a" | "mp4" | "aac" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/ogg; codecs=opus",
        "wav" | "wave" => "audio/wav",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::temp_dir;

    const SONG: &str = "/media/A%20B/S%C3%B3ng%20%231.mp3";

    fn header<'a>(reply: &'a Reply, name: &str) -> &'a str {
        reply.headers().get(name).map_or("", |v| v.to_str().unwrap())
    }

    #[test]
    fn decodes_each_part_of_the_path() {
        assert_eq!(media_path(SONG).as_deref(), Some("A B/Sóng #1.mp3"));
        assert_eq!(media_path("/index.html"), None);
        assert_eq!(media_path("/media/%E0"), None);
    }

    #[test]
    fn serves_a_song_whole_in_ranges_or_not_at_all() {
        let temp = temp_dir();
        temp.file("A B/Sóng #1.mp3", "0123456789");
        temp.file("Empty.mp3", "");
        let get = |range| media(Some(temp.path()), SONG, range);
        let whole = get(None);
        assert_eq!((whole.status().as_u16(), whole.body().as_slice()), (200, &b"0123456789"[..]));
        assert_eq!(header(&whole, "content-type"), "audio/mpeg");
        assert_eq!(header(&whole, "accept-ranges"), "bytes");
        let part = get(Some("bytes=3-5"));
        assert_eq!((part.status().as_u16(), part.body().as_slice()), (206, &b"345"[..]));
        assert_eq!(header(&part, "content-range"), "bytes 3-5/10");
        assert_eq!(header(&part, "content-length"), "3");
        assert_eq!(get(Some("bytes=-3")).body(), b"789");
        let beyond = get(Some("bytes=20-"));
        assert_eq!((beyond.status().as_u16(), header(&beyond, "content-range")), (416, "bytes */10"));
        let empty = |range| media(Some(temp.path()), "/media/Empty.mp3", range).status().as_u16();
        assert_eq!((empty(None), empty(Some("bytes=0-9"))), (200, 416));
    }

    #[test]
    fn refuses_paths_outside_the_folder_other_files_and_no_folder() {
        let temp = temp_dir();
        temp.file("Music/notes.txt", "x");
        temp.file("Music/Album.mp3/a.txt", "x");
        temp.file("secret.mp3", "x");
        let music = temp.path().join("Music");
        let status = |path: &str| media(Some(&music), path, None).status().as_u16();
        assert_eq!(status("/media/..%2Fsecret.mp3"), 403);
        assert_eq!(status("/media/../secret.mp3"), 403);
        assert_eq!(status("/media/%2Fetc%2Fpasswd"), 403);
        for gone in ["Gone.mp3", "notes.txt", "Album.mp3", "%E0"] {
            assert_eq!(status(&format!("/media/{gone}")), 404, "{gone}");
        }
        assert_eq!(media(None, SONG, None).status().as_u16(), 404);
    }

    #[test]
    fn serves_a_stored_cover_by_its_id_and_nothing_else() {
        let temp = temp_dir();
        temp.file("library.json", "{}");
        let index = IndexFolder::new(temp.path().into());
        let id = "c".repeat(64);
        index.save_cover(&id, "image/png", &[7, 8]).unwrap();
        let found = cover(Some(&index), &id);
        assert_eq!((header(&found, "content-type"), found.body().as_slice()), ("image/png", &[7, 8][..]));
        for other in ["..%2Flibrary.json", "../library.json", &"d".repeat(64)] {
            assert_eq!(cover(Some(&index), other).status().as_u16(), 404);
        }
        assert_eq!(cover(None, &id).status().as_u16(), 404);
    }

    #[test]
    fn reads_range_headers() {
        let parse = |header: &str| parse_range(Some(header), 10);
        assert_eq!(parse_range(None, 10), Part::Whole);
        assert_eq!(parse("bytes=2-5"), Part::Bytes(2, 5));
        assert_eq!(parse("bytes=4-"), Part::Bytes(4, 9));
        assert_eq!(parse("bytes=-3"), Part::Bytes(7, 9));
        assert_eq!(parse("bytes=-30"), Part::Bytes(0, 9));
        assert_eq!(parse("bytes=8-100"), Part::Bytes(8, 9));
        for beyond in ["bytes=10-", "bytes=-0", "bytes=5-4", "bytes=99999999999999999999-"] {
            assert_eq!(parse(beyond), Part::Unsatisfiable, "{beyond}");
        }
        for other in ["bytes=0-1,4-5", "bytes=-", "lines=1-2", "bytes=+1-2", ""] {
            assert_eq!(parse(other), Part::Whole, "{other}");
        }
    }
}

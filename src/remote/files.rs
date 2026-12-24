// Folders and files for a phone.

use std::fs::Metadata;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, html};
use serde_json::{Value, json};

use crate::marks::percent_decode;
use crate::preview::extension;

const MOST_ENTRIES: usize = 5000;
const MOST_TEXT: u64 = 2 * 1024 * 1024;

/// How the app shows a file, and its type.
pub fn kind(path: &Path) -> (&'static str, &'static str) {
    match extension(path).as_str() {
        "png" => ("image", "image/png"),
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "gif" => ("image", "image/gif"),
        "bmp" => ("image", "image/bmp"),
        "webp" => ("image", "image/webp"),
        "avif" => ("image", "image/avif"),
        "ico" => ("image", "image/x-icon"),
        "svg" => ("image", "image/svg+xml"),
        "md" | "markdown" | "mdx" => ("markdown", "text/plain; charset=utf-8"),
        "pdf" => ("pdf", "application/pdf"),
        "mp4" | "m4v" => ("video", "video/mp4"),
        "mov" => ("video", "video/quicktime"),
        "webm" => ("video", "video/webm"),
        "mkv" => ("video", "video/x-matroska"),
        "mp3" => ("audio", "audio/mpeg"),
        "wav" => ("audio", "audio/wav"),
        "ogg" | "opus" => ("audio", "audio/ogg"),
        "m4a" => ("audio", "audio/mp4"),
        "flac" => ("audio", "audio/flac"),
        "html" | "htm" => ("html", "text/html; charset=utf-8"),
        "css" => ("text", "text/css; charset=utf-8"),
        "js" | "mjs" => ("text", "text/javascript; charset=utf-8"),
        "json" => ("text", "application/json"),
        "woff2" => ("other", "font/woff2"),
        "doc" => ("other", "application/msword"),
        "docx" => ("other", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        "xls" => ("other", "application/vnd.ms-excel"),
        "xlsx" => ("other", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        "ppt" => ("other", "application/vnd.ms-powerpoint"),
        "pptx" => ("other", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
        "odt" => ("other", "application/vnd.oasis.opendocument.text"),
        "rtf" => ("other", "application/rtf"),
        "epub" => ("other", "application/epub+zip"),
        "zip" => ("other", "application/zip"),
        "apk" => ("other", "application/vnd.android.package-archive"),
        "exe" | "dll" | "msi" | "7z" | "gz" | "tar" | "bin" | "iso" => ("other", "application/octet-stream"),
        _ => ("text", "application/octet-stream"),
    }
}

fn hidden(_about: &Metadata) -> bool {
    #[cfg(windows)]
    return std::os::windows::fs::MetadataExt::file_attributes(_about) & 2 != 0;
    #[cfg(not(windows))]
    false
}

/// What is in a folder. Without one: the places to start from.
pub fn list(path: &str) -> Result<Value, String> {
    if path.is_empty() {
        let drives = ('A'..='Z').filter(|_| cfg!(windows)).map(|c| PathBuf::from(format!("{c}:\\")));
        let known = [dirs::home_dir(), dirs::desktop_dir(), dirs::document_dir(), dirs::download_dir()];
        let known = known.into_iter().chain([dirs::picture_dir(), dirs::video_dir()]).flatten();
        let root = (!cfg!(windows)).then(|| PathBuf::from("/"));
        let places = known.chain(drives).chain(root).filter(|p| p.is_dir());
        let entry = |p: PathBuf| {
            let name = p.file_name().map_or(p.to_string_lossy(), |n| n.to_string_lossy()).into_owned();
            let name = if Some(&p) == dirs::home_dir().as_ref() { "Home".into() } else { name };
            json!({ "name": name, "path": p.to_string_lossy(), "folder": true })
        };
        return Ok(json!({ "path": "", "entries": places.map(entry).collect::<Vec<_>>() }));
    }
    let folder = absolute(path)?;
    let read = std::fs::read_dir(&folder).map_err(|e| format!("{path} cannot be opened: {e}"))?;
    let mut entries: Vec<(bool, String, Value)> = read
        .flatten()
        .filter_map(|entry| {
            // Of what a link leads to, if that is still there.
            let about = std::fs::metadata(entry.path()).or_else(|_| entry.metadata()).ok()?;
            if hidden(&about) {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let changed = about.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|t| t.as_secs());
            let value = json!({
                "name": name, "path": entry.path().to_string_lossy(), "folder": about.is_dir(), "size": about.len(),
                "changed": changed, "kind": kind(&entry.path()).0,
            });
            Some((!about.is_dir(), name.to_lowercase(), value))
        })
        .collect();
    entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let more = entries.len().saturating_sub(MOST_ENTRIES);
    let entries: Vec<Value> = entries.into_iter().take(MOST_ENTRIES).map(|e| e.2).collect();
    let parent = folder.parent().map(|p| p.to_string_lossy());
    Ok(json!({ "path": folder.to_string_lossy(), "parent": parent, "entries": entries, "more": more }))
}

/// Windows would sign in to \\server\share just to look at it.
pub fn absolute(path: &str) -> Result<PathBuf, String> {
    let found = PathBuf::from(path);
    if !found.is_absolute() || path.replace('/', "\\").starts_with("\\\\") {
        return Err(format!("{path} is not a file on this computer."));
    }
    Ok(found)
}

/// Text, or Markdown as HTML that cannot run anything.
pub fn text(path: &str) -> Result<Value, String> {
    let path = absolute(path)?;
    let wrong = |e: std::io::Error| format!("{} cannot be opened: {e}", path.display());
    let file = std::fs::File::open(&path).map_err(wrong)?;
    let size = file.metadata().map_err(wrong)?.len();
    let mut bytes = Vec::new();
    file.take(MOST_TEXT).read_to_end(&mut bytes).map_err(wrong)?;
    if bytes.iter().take(8192).any(|&b| b == 0) {
        return Ok(json!({ "binary": true, "size": size }));
    }
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).into_owned();
    let cut = size > MOST_TEXT;
    if kind(&path).0 == "markdown" {
        return Ok(json!({ "html": markdown(&text, path.parent().unwrap_or(Path::new("/"))), "cut": cut }));
    }
    Ok(json!({ "text": text, "cut": cut }))
}

/// Of raw HTML only the words are left, addresses are only ones that are safe, and pictures from the web are left out: a document
/// cannot run anything, and cannot tell anyone that it was read.
fn markdown(source: &str, folder: &Path) -> String {
    let local = |url: &str| -> Option<PathBuf> {
        let name = percent_decode(url.split(['#', '?']).next()?);
        if name.is_empty() || name.contains("://") || (url.contains(':') && !Path::new(&name).is_absolute()) {
            return None;
        }
        absolute(&folder.join(name).to_string_lossy()).ok()
    };
    let link = |url: CowStr| -> String {
        let lower = url.to_ascii_lowercase();
        if ["http://", "https://", "mailto:"].iter().any(|s| lower.starts_with(s)) {
            return url.into_string();
        }
        local(&url).map_or("#".into(), |path| format!("#file={}", encode(&path.to_string_lossy())))
    };
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events = Parser::new_ext(source, options).map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) => Event::Text(without_tags(&text).into()),
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
            Event::Start(Tag::Link { link_type, dest_url: link(dest_url).into(), title, id })
        }
        Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
            let path = local(&dest_url).filter(|p| kind(p).0 == "image");
            let url = path.map_or("#".into(), |p| format!("/api/file?path={}", encode(&p.to_string_lossy())));
            Event::Start(Tag::Image { link_type, dest_url: url.into(), title, id })
        }
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

fn without_tags(html: &str) -> String {
    let parts = html.split('<').enumerate();
    parts.filter_map(|(i, part)| if i == 0 { Some(part) } else { part.split_once('>').map(|p| p.1) }).collect()
}

pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'~' => out.push(byte as char),
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out
}

/// A file below a folder. Nothing in the address, and no link in the folder, leads out of it.
pub fn inside(folder: &Path, rest: &str) -> Option<PathBuf> {
    let rest = PathBuf::from(percent_decode(rest));
    if !rest.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let file = folder.join(rest).canonicalize().ok()?;
    (file.starts_with(folder.canonicalize().ok()?) && file.is_file()).then_some(file)
}

/// The part of a file that `Range` asks for: where it starts and how long it is. None if there is no such part.
pub fn part(range: Option<&str>, size: u64) -> Option<(u64, u64)> {
    let Some(wanted) = range.and_then(|r| r.strip_prefix("bytes=")).filter(|r| !r.contains(',')) else {
        return Some((0, size));
    };
    let (from, to) = wanted.split_once('-')?;
    let (from, to) = match (from.trim().parse::<u64>(), to.trim().parse::<u64>()) {
        (Ok(from), Ok(to)) => (from, to.min(size.checked_sub(1)?)),
        (Ok(from), Err(_)) => (from, size.checked_sub(1)?),
        (Err(_), Ok(last)) => (size.saturating_sub(last), size.checked_sub(1)?),
        _ => return Some((0, size)),
    };
    (from <= to && from < size).then(|| (from, to - from + 1))
}

pub fn open_at(path: &Path, from: u64) -> std::io::Result<std::fs::File> {
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(from))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_cannot_run_anything() {
        let folder = std::env::temp_dir();
        let html = markdown(
            "# Hi <script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n[a](javascript:alert(1)) [b](JaVaScRiPt:x) \
             [c](https://a.b/\"onclick=x) [d](data:text/html,x) [e](notes/more.md#top) ![p](http://a.b/spy.png) \
             ![q](my%20cat.png) [f](//evil/share)\n\n```html\n<b>\n```\n",
            &folder,
        );
        assert_eq!(without_tags("<p a=\"b\">Hi</p> there<br"), "Hi there");
        for bad in ["<script", "<img src=x", "href=\"javascript", "href=\"JaVa", "href=\"data", "spy.png", "\"onclick"]
        {
            assert!(!html.contains(bad), "{bad} in {html}");
        }
        for good in ["<h1>", "href=\"https://a.b/", "href=\"#file=", "more.md\"", "/api/file?path=", "my%20cat.png"] {
            assert!(html.contains(good), "no {good} in {html}");
        }
    }

    #[test]
    fn ranges() {
        for (range, want) in [
            (None, Some((0, 100))),
            (Some("bytes=0-"), Some((0, 100))),
            (Some("bytes=10-19"), Some((10, 10))),
            (Some("bytes=90-500"), Some((90, 10))),
            (Some("bytes=-5"), Some((95, 5))),
            (Some("bytes=100-"), None),
            (Some("bytes=20-10"), None),
            (Some("bytes=1-2,4-5"), Some((0, 100))),
        ] {
            assert_eq!(part(range, 100), want, "{range:?}");
        }
        assert_eq!((part(None, 0), part(Some("bytes=0-"), 0)), (Some((0, 0)), None));
    }

    #[test]
    fn a_page_cannot_reach_files_outside_of_its_folder() {
        let folder = std::env::temp_dir().join(format!("ffs-inside-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("site/css")).unwrap();
        std::fs::write(folder.join("secret"), "x").unwrap();
        std::fs::write(folder.join("site/css/a b.css"), "x").unwrap();
        let site = folder.join("site");
        assert!(inside(&site, "css/a%20b.css").is_some());
        for bad in
            ["../secret", "%2e%2e/secret", "css/../../secret", "..%5Csecret", "/etc/passwd", "C:/Windows/win.ini", ""]
        {
            assert!(inside(&site, bad).is_none(), "{bad}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}

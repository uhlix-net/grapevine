//! Link previews: the title, short description and picture a web page offers for sharing (its
//! "Open Graph" tags, which chat apps use for their link cards).
//!
//! A page is only fetched for a link the person writes, sends, or asks to preview: a link
//! someone else sent isn't opened by itself (that would tell its owner the message was read).
//! Claude's own pages are the exception: only Anthropic sees those requests.
//! Only http(s) addresses on the internet are fetched (never this computer or the local
//! network), without cookies, with time and size limits.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;

/// What a link's preview shows.
pub struct Card {
    pub url: String,
    /// The site's name (or its address without "www.").
    pub site: String,
    pub title: String,
    pub description: String,
    /// The page's picture, made small for showing.
    pub image: Option<egui::ColorImage>,
    /// The same picture as a small JPEG, for sending along with a Signal message.
    pub image_file: Option<Vec<u8>>,
}

/// Where a link's preview is.
#[derive(Clone)]
pub enum Shown {
    Loading,
    Ready(Arc<Card>, Option<egui::TextureHandle>),
    /// The page couldn't be read or has nothing to show.
    Failed,
}

enum Entry {
    Loading,
    Ready(Arc<Card>, Option<egui::TextureHandle>),
    Failed,
}

/// Every preview fetched in this run, by link. Cheap to clone.
#[derive(Clone)]
pub struct Previews {
    inner: Arc<Inner>,
}

struct Inner {
    map: Mutex<HashMap<String, Entry>>,
    fetcher: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
    ctx: egui::Context,
    /// Checks (`--screenshot`) never go online.
    offline: bool,
}

impl Previews {
    pub fn new(ctx: &egui::Context, offline: bool) -> Self {
        Self {
            inner: Arc::new(Inner {
                map: Mutex::new(HashMap::new()),
                fetcher: Mutex::new(None),
                ctx: ctx.clone(),
                offline,
            }),
        }
    }

    /// The preview of a link, if it was asked for; its picture is made ready to draw here.
    pub fn get(&self, url: &str) -> Option<Shown> {
        let mut map = self.inner.map.lock().unwrap();
        Some(match map.get_mut(url)? {
            Entry::Loading => Shown::Loading,
            Entry::Failed => Shown::Failed,
            Entry::Ready(card, tex) => {
                if tex.is_none() {
                    if let Some(img) = &card.image {
                        *tex = Some(self.inner.ctx.load_texture(
                            format!("link-preview {url}"),
                            img.clone(),
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
                Shown::Ready(card.clone(), tex.clone())
            }
        })
    }

    /// Fetch a link's preview (once) in the background.
    pub fn request(&self, url: &str) {
        let mut map = self.inner.map.lock().unwrap();
        if map.contains_key(url) {
            return;
        }
        if self.inner.offline || !allowed(url) {
            map.insert(url.to_owned(), Entry::Failed);
            return;
        }
        map.insert(url.to_owned(), Entry::Loading);
        drop(map);
        let mut fetcher = self.inner.fetcher.lock().unwrap();
        let tx = fetcher.get_or_insert_with(|| start_fetcher(self.clone()));
        if tx.send(url.to_owned()).is_err() {
            self.inner.map.lock().unwrap().insert(url.to_owned(), Entry::Failed);
        }
    }

    /// A preview known without fetching (one a Signal message came with, or a check's sample).
    pub fn put(&self, card: Card) {
        let url = card.url.clone();
        let mut map = self.inner.map.lock().unwrap();
        if !matches!(map.get(&url), Some(Entry::Ready(..))) {
            map.insert(url, Entry::Ready(Arc::new(card), None));
        }
    }

    fn finish(&self, url: String, card: Option<Card>) {
        let entry = match card {
            Some(c) => Entry::Ready(Arc::new(c), None),
            None => Entry::Failed,
        };
        self.inner.map.lock().unwrap().insert(url, entry);
        self.inner.ctx.request_repaint();
    }
}

/// Whether a link someone else sent is previewed without being asked: Claude's pages only.
pub fn loads_by_itself(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    u.scheme() == "https"
        && u.host_str().is_some_and(|h| {
            ["claude.ai", "claude.site"].iter().any(|site| h == *site || h.strip_suffix(site).is_some_and(|s| s.ends_with('.')))
        })
        && allowed(url)
}

#[test]
fn only_claude_links_load_by_themselves() {
    for url in ["https://claude.ai/public/artifacts/abc", "https://claude.ai/share/x", "https://abc.claude.site/y"] {
        assert!(loads_by_itself(url), "{url}");
    }
    for url in ["http://claude.ai/share/x", "https://notclaude.ai/x", "https://claude.ai.evil.com/x", "https://claude.ai@evil.com/x", "https://example.com/claude.ai"] {
        assert!(!loads_by_itself(url), "{url}");
    }
}

/// One background thread fetches previews, several at a time.
fn start_fetcher(previews: Previews) -> tokio::sync::mpsc::UnboundedSender<String> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    // If the thread can't start, its receiver is dropped and every request fails at once.
    let _ = std::thread::Builder::new().name("link-previews".into()).spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        let Some(client) = client() else { return };
        rt.block_on(async move {
            while let Some(url) = rx.recv().await {
                let (client, previews) = (client.clone(), previews.clone());
                tokio::spawn(async move {
                    let card = fetch(&client, &url).await;
                    previews.finish(url, card);
                });
            }
        });
    });
    tx
}

fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        // A browser's name: many sites only give their sharing details to browsers.
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0 Safari/537.36")
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 6 {
                attempt.error("too many redirects")
            } else if !allowed(attempt.url().as_str()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .ok()
}

/// Some pages (video sites) put a megabyte of scripts before their sharing details.
const PAGE_LIMIT: usize = 3 * 1024 * 1024;
const PICTURE_LIMIT: usize = 4 * 1024 * 1024;

async fn fetch(client: &reqwest::Client, url: &str) -> Option<Card> {
    let resp = client
        .get(url)
        .header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml;q=0.9,image/*;q=0.8,*/*;q=0.5")
        .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.8")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() || !allowed(resp.url().as_str()) {
        return None;
    }
    let page = resp.url().clone();
    let host = page.host_str().unwrap_or_default().trim_start_matches("www.").to_owned();
    let kind = content_type(&resp);

    // A link straight to a picture is its own preview.
    if kind.starts_with("image/") {
        let bytes = read(resp, PICTURE_LIMIT, false).await?;
        let (image, file) = picture(&bytes)?;
        let name = page.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default();
        let title = if name.is_empty() { host.clone() } else { decode_percent(name) };
        return Some(Card { url: url.to_owned(), site: host, title, description: String::new(), image: Some(image), image_file: Some(file) });
    }
    if !kind.is_empty() && !kind.contains("html") {
        return None;
    }
    let body = read(resp, PAGE_LIMIT, true).await?;
    let html = String::from_utf8_lossy(&body);
    let info = page_info(&html);
    if info.title.is_empty() && info.description.is_empty() && info.image.is_empty() {
        return None;
    }
    let mut card = Card {
        url: url.to_owned(),
        site: if info.site.is_empty() { host.clone() } else { info.site },
        title: if info.title.is_empty() { host } else { info.title },
        description: info.description,
        image: None,
        image_file: None,
    };
    if let Ok(pic) = page.join(&info.image) {
        if !info.image.is_empty() && allowed(pic.as_str()) {
            if let Some(resp) = client.get(pic).send().await.ok().filter(|r| r.status().is_success()) {
                if allowed(resp.url().as_str()) && content_type(&resp).starts_with("image/") {
                    if let Some((image, file)) = read(resp, PICTURE_LIMIT, false).await.and_then(|b| picture(&b)) {
                        card.image = Some(image);
                        card.image_file = Some(file);
                    }
                }
            }
        }
    }
    Some(card)
}

fn content_type(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Reads a reply's body up to `limit` bytes. A page stops early once its head is read (and is
/// cut at the limit); a picture over the limit is refused.
async fn read(mut resp: reqwest::Response, limit: usize, page: bool) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        // Only the new bytes (and a tag's width before them) are searched for the head's end.
        let from = buf.len().saturating_sub(8);
        buf.extend_from_slice(&chunk);
        if page && find_ci(&buf[from..], b"</head") {
            break;
        }
        if buf.len() > limit {
            if !page {
                return None;
            }
            buf.truncate(limit);
            break;
        }
    }
    Some(buf)
}

fn find_ci(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

/// A picture made small for the screen, and as a small JPEG for sending.
fn picture(bytes: &[u8]) -> Option<(egui::ColorImage, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?;
    if img.width() < 16 || img.height() < 16 {
        return None;
    }
    let small = img.thumbnail(480, 480);
    let rgba = small.to_rgba8();
    let color = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
    let mut file = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(small.to_rgb8()).write_to(&mut file, image::ImageFormat::Jpeg).ok()?;
    Some((color, file.into_inner()))
}

/// Only web addresses on the internet: not this computer, the local network or other schemes.
pub fn allowed(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else { return false };
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    match u.host() {
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d.contains('.')
                && !d.ends_with(".localhost")
                && !d.ends_with(".local")
                && !d.ends_with(".internal")
                && !d.ends_with(".lan")
                && !d.ends_with(".home.arpa")
        }
        Some(url::Host::Ipv4(ip)) => {
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                || ip.is_multicast()
                || ip.is_documentation()
                || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64))
        }
        Some(url::Host::Ipv6(ip)) => {
            let first = ip.segments()[0];
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || ip.to_ipv4_mapped().is_some())
        }
        None => false,
    }
}

/// The first web link in a message, as it would be opened.
pub fn first_url(text: &str) -> Option<String> {
    links(text).into_iter().next().map(|(_, url)| url)
}

/// Every web link in `text`: where it sits (bytes) and the address it opens.
pub fn links(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut found = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')) {
        let lower = word.to_ascii_lowercase();
        let start = ["https://", "http://", "www."].iter().filter_map(|p| lower.find(p)).min();
        let Some(start) = start else { continue };
        let mut link = &word[start..];
        // Punctuation after a link belongs to the sentence, not the link.
        loop {
            let trimmed = link.trim_end_matches(['.', ',', '!', '?', ';', ':', '\'', '*', '…']);
            let trimmed = if trimmed.ends_with(')') && trimmed.matches('(').count() < trimmed.matches(')').count() {
                &trimmed[..trimmed.len() - 1]
            } else if trimmed.ends_with(']') && !trimmed.contains('[') {
                &trimmed[..trimmed.len() - 1]
            } else {
                trimmed
            };
            if trimmed.len() == link.len() {
                break;
            }
            link = trimmed;
        }
        if link.len() > 2048 {
            continue;
        }
        let full = if link.to_ascii_lowercase().starts_with("www.") { format!("https://{link}") } else { link.to_owned() };
        if let Ok(u) = reqwest::Url::parse(&full) {
            if u.host_str().is_some_and(|h| h.contains('.') && !h.starts_with('.') && !h.ends_with('.')) {
                let at = link.as_ptr() as usize - text.as_ptr() as usize;
                found.push((at..at + link.len(), full));
            }
        }
    }
    found
}

#[derive(Default, Debug, PartialEq)]
struct PageInfo {
    title: String,
    description: String,
    site: String,
    image: String,
}

/// The sharing details in a page's head.
fn page_info(html: &str) -> PageInfo {
    // Lower-casing only ASCII keeps every byte where it was, so places found in `lower` fit `html`.
    let lower = html.to_ascii_lowercase();
    let mut meta: HashMap<String, String> = HashMap::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find("<meta") {
        let start = at + i;
        let Some(end) = lower[start..].find('>').map(|e| start + e) else { break };
        let attrs = attributes(&html[start + 5..end]);
        let key = attrs.get("property").or_else(|| attrs.get("name")).or_else(|| attrs.get("itemprop"));
        if let (Some(k), Some(v)) = (key, attrs.get("content")) {
            meta.entry(k.to_ascii_lowercase()).or_insert_with(|| v.clone());
        }
        at = end + 1;
    }
    let pick = |keys: &[&str]| keys.iter().find_map(|k| meta.get(*k).map(|v| clean(v)).filter(|v| !v.is_empty())).unwrap_or_default();
    let mut title = pick(&["og:title", "twitter:title"]);
    if title.is_empty() {
        if let Some(i) = lower.find("<title") {
            if let Some(open) = lower[i..].find('>').map(|o| i + o + 1) {
                if let Some(close) = lower[open..].find("</title").map(|c| open + c) {
                    title = clean(&html[open..close]);
                }
            }
        }
    }
    PageInfo {
        title: cut(&title, 160),
        description: cut(&pick(&["og:description", "twitter:description", "description"]), 300),
        site: cut(&pick(&["og:site_name", "application-name"]), 60),
        image: pick(&["og:image", "og:image:url", "og:image:secure_url", "twitter:image", "twitter:image:src", "image"]),
    }
}

/// A tag's attributes (names lower-cased, values with entities decoded).
fn attributes(tag: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let b = tag.as_bytes();
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let name_start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'/' {
            i += 1;
        }
        let name = tag[name_start..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            let value = if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let s = i + 1;
                let e = b[s..].iter().position(|&c| c == q).map_or(b.len(), |p| s + p);
                i = (e + 1).min(b.len());
                &tag[s..e]
            } else {
                let s = i;
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                &tag[s..i]
            };
            if !name.is_empty() {
                out.entry(name).or_insert_with(|| entities(value));
            }
        } else if name.is_empty() {
            i += 1;
        }
    }
    out
}

/// Turns `&amp;`, `&#39;`, `&#x2019;` and the like back into characters.
fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(semi) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            "hellip" => Some('…'),
            "rsquo" => Some('’'),
            "lsquo" => Some('‘'),
            "rdquo" => Some('”'),
            "ldquo" => Some('“'),
            _ if name.starts_with("#x") || name.starts_with("#X") => {
                u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32)
            }
            _ if name.starts_with('#') => name[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// One line of text: entities decoded, runs of spaces and line breaks made single spaces.
fn clean(s: &str) -> String {
    entities(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut t: String = s.chars().take(max).collect();
    t = t.trim_end().to_owned();
    t.push('…');
    t
}

fn decode_percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && s.is_char_boundary(i + 3) {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `--fetch-preview <link>`: fetch one link's preview and print what it found (for checking
/// previews against real sites; nothing else runs).
pub fn print_preview(url: &str) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    let Some(client) = client() else { return };
    let link = first_url(url).unwrap_or_else(|| url.to_owned());
    if !allowed(&link) {
        println!("not fetched: only web links on the internet are previewed");
        return;
    }
    match rt.block_on(fetch(&client, &link)) {
        Some(c) => println!(
            "site: {}\ntitle: {}\ndescription: {}\npicture: {}",
            c.site,
            c.title,
            c.description,
            match (&c.image, &c.image_file) {
                (Some(i), Some(f)) => format!("{}x{} ({} KB to send)", i.resolution()[0], i.resolution()[1], f.len() / 1024),
                _ => "none".into(),
            }
        ),
        None => println!("no preview"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links_in_text() {
        assert_eq!(first_url("see https://example.com/a?b=1, ok"), Some("https://example.com/a?b=1".into()));
        assert_eq!(first_url("(www.example.org/x)"), Some("https://www.example.org/x".into()));
        assert_eq!(first_url("wiki: https://en.wikipedia.org/wiki/Rust_(language)."), Some("https://en.wikipedia.org/wiki/Rust_(language)".into()));
        assert_eq!(first_url("no link here"), None);
        assert_eq!(first_url("http://localhost"), None);
    }

    #[test]
    fn finds_every_link_and_its_place() {
        let text = "é https://a.example/x, then\nwww.b.example.";
        let found = links(text);
        assert_eq!(found.iter().map(|(r, _)| &text[r.clone()]).collect::<Vec<_>>(), ["https://a.example/x", "www.b.example"]);
        assert_eq!(found[1].1, "https://www.b.example");
        assert!(links("no links here").is_empty());
    }

    #[test]
    fn only_internet_addresses() {
        assert!(allowed("https://example.com/x"));
        assert!(!allowed("http://192.168.1.1/"));
        assert!(!allowed("http://127.0.0.1:8080/"));
        assert!(!allowed("http://[::1]/"));
        assert!(!allowed("http://printer.local/"));
        assert!(!allowed("file:///C:/Windows"));
        assert!(!allowed("https://user:pw@example.com/"));
    }

    #[test]
    fn reads_sharing_details() {
        let html = r#"<html><head><title>Fallback</title>
            <meta property="og:title" content="Ridge Loop &amp; Falls">
            <meta name='description' content='A  6 mile
              loop &#8211; great views'>
            <meta content="/img/ridge.jpg" property=og:image />
            <meta property="og:site_name" content="Trail Notes"></head>"#;
        let info = page_info(html);
        assert_eq!(info.title, "Ridge Loop & Falls");
        assert_eq!(info.description, "A 6 mile loop – great views");
        assert_eq!(info.image, "/img/ridge.jpg");
        assert_eq!(info.site, "Trail Notes");
        assert_eq!(page_info("<title> Only a title </title>").title, "Only a title");
    }
}

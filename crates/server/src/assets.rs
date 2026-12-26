//! The dashboard, embedded at build time by `build.rs`.
//!
//! Nuxt runs as a static single-page app, so a route that was not prerendered still has
//! to load `index.html` and let the client router take over. That fallback only applies
//! to paths that do not look like files: a missing script must 404, not return HTML.

include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

pub fn embedded() -> bool {
    !FILES.is_empty()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Served<'a> {
    File { bytes: &'a [u8], mime: &'a str },
    Missing,
    NotBuilt,
}

fn lookup(path: &str) -> Option<&'static [u8]> {
    FILES.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

pub fn resolve(path: &str) -> Served<'static> {
    if !embedded() {
        return Served::NotBuilt;
    }
    let trimmed = path.trim_start_matches('/');
    if trimmed.split('/').any(|seg| seg == "..") {
        return Served::Missing;
    }
    let candidates = if trimmed.is_empty() {
        vec!["index.html".to_string()]
    } else {
        vec![
            trimmed.to_string(),
            format!("{}/index.html", trimmed.trim_end_matches('/')),
        ]
    };
    for c in &candidates {
        if let Some(bytes) = lookup(c) {
            return Served::File {
                bytes,
                mime: mime_for(c),
            };
        }
    }
    let last = trimmed.rsplit('/').next().unwrap_or("");
    if last.contains('.') {
        return Served::Missing;
    }
    match lookup("index.html").or_else(|| lookup("200.html")) {
        Some(bytes) => Served::File {
            bytes,
            mime: "text/html; charset=utf-8",
        },
        None => Served::Missing,
    }
}

fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

//! What must not leave with an export: keys and mail addresses, looked for in everything that
//! would be written. A finding says what it is and where, never the value itself, which may end
//! up in a terminal's history or an agent's transcript.
//!
//! It knows keys by their form. It cannot know a customer's name, an internal address, or a key
//! of a form that is not listed here.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use crate::util::hash_fields;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    AccessKey,
    PrivateKey,
    Password,
    MailAddress,
}

impl What {
    fn looks_like(self) -> &'static str {
        match self {
            What::AccessKey => "an access key",
            What::PrivateKey => "a private key",
            What::Password => "a password or key",
            What::MailAddress => "a mail address",
        }
    }
}

/// One key or address, and every place it stands in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub what: What,
    pub places: Vec<String>,
    /// Kept for [`code`] alone, and never written or printed.
    #[serde(skip)]
    value: Hidden,
}

/// What was found. It does not print itself, so that no message can show it by mistake.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Hidden(String);
impl std::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(not shown)")
    }
}

/// A short code for exactly these findings. The developer's yes is given with it, so that it
/// does not cover a key that came later. Where they stand and in which order does not count.
pub fn code(findings: &[Finding]) -> String {
    let mut each: Vec<[&str; 2]> = findings
        .iter()
        .map(|f| [f.what.looks_like(), f.value.0.as_str()])
        .collect();
    each.sort_unstable();
    hash_fields(&each.concat())[..8].to_string()
}

/// Each finding in a sentence, for the command's answer.
pub fn say(findings: &[Finding]) -> String {
    let each: Vec<String> = findings
        .iter()
        .map(|f| {
            format!(
                "{}: looks like {}.",
                f.places.join("; "),
                f.what.looks_like()
            )
        })
        .collect();
    each.join(" ")
}

/// Only how many, for the package itself: where they are would lead a reader to them.
pub fn count(findings: &[Finding]) -> String {
    let mails = findings
        .iter()
        .filter(|f| f.what == What::MailAddress)
        .count();
    let keys = findings.len() - mails;
    let mut parts = Vec::new();
    if keys > 0 {
        parts.push(format!(
            "{keys} possible key{}",
            if keys == 1 { "" } else { "s" }
        ));
    }
    if mails > 0 {
        parts.push(format!(
            "{mails} possible mail address{}",
            if mails == 1 { "" } else { "es" }
        ));
    }
    parts.join(" and ")
}

/// Look through the files as they would be written. `record` is where their words come from, as
/// (name, value) pairs: a place there says more than a line in a file.
pub fn look(files: &[(String, String)], record: &[(String, Value)]) -> Vec<Finding> {
    let mut found: Vec<(What, String)> = Vec::new();
    let mut in_files: HashMap<(What, String), Vec<String>> = HashMap::new();
    let mut add = |hit: Hit, place: String| {
        let one = (hit.what, hit.value);
        let places = in_files.entry(one.clone()).or_default();
        if places.is_empty() {
            found.push(one);
        }
        places.push(place);
    };
    for (path, text) in files {
        if path.ends_with(".json") {
            // Its strings as they are read, not as they are escaped.
            let mut strings = Vec::new();
            words_in(
                &serde_json::from_str(text).unwrap_or(Value::String(text.clone())),
                path,
                &mut strings,
            );
            for (at, s) in &strings {
                for hit in in_text(s) {
                    add(hit, at.clone());
                }
            }
        } else {
            let (mut line, mut upto) = (1, 0);
            for hit in in_text(text) {
                line += text[upto..hit.from].matches('\n').count();
                upto = hit.from;
                add(hit, format!("{path}, line {line}"));
            }
        }
    }
    if found.is_empty() {
        return Vec::new();
    }
    let mut strings = Vec::new();
    for (name, value) in record {
        words_in(value, name, &mut strings);
    }
    let mut named: HashMap<(What, String), Vec<String>> = HashMap::new();
    for (at, s) in &strings {
        for hit in in_text(s) {
            named
                .entry((hit.what, hit.value))
                .or_default()
                .push(at.clone());
        }
    }
    found
        .into_iter()
        .map(|one| {
            let places = named.remove(&one).or_else(|| in_files.remove(&one));
            let mut seen = HashSet::new();
            Finding {
                places: places
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| without_values(&p, &one.1))
                    .filter(|p| seen.insert(p.clone()))
                    .collect(),
                what: one.0,
                value: Hidden(one.1),
            }
        })
        .collect()
}

/// A place is made of names that people choose, and a name can hold a key or an address, too.
fn without_values(place: &str, value: &str) -> String {
    let place = place.replace(value, "…");
    let mut out = String::new();
    let mut upto = 0;
    for hit in in_text(&place) {
        out.push_str(&place[upto..hit.from]);
        out.push('…');
        if hit.what == What::PrivateKey {
            // The key itself comes after its first line.
            return out;
        }
        upto = hit.to;
    }
    out.push_str(&place[upto..]);
    out
}

/// Every string in a value, with the names that lead to it.
fn words_in(v: &Value, at: &str, out: &mut Vec<(String, String)>) {
    match v {
        Value::String(s) => out.push((at.to_string(), s.clone())),
        Value::Array(xs) => {
            for (i, x) in xs.iter().enumerate() {
                match x.get("ref").and_then(Value::as_str) {
                    Some(r) => words_in(x, &format!("{at}, {r}"), out),
                    None if xs.len() > 1 => words_in(x, &format!("{at} {}", i + 1), out),
                    None => words_in(x, at, out),
                }
            }
        }
        Value::Object(o) => {
            for (k, x) in o {
                let name = match k.as_str() {
                    // Said again from the amendments, which are named themselves.
                    "changed" | "original_text" => continue,
                    "source_quote" => "quote".to_string(),
                    "source_ref" => "source".into(),
                    "source_text" => "the ticket's own text".into(),
                    "mermaid" => "diagram".into(),
                    "amendments" => "amendment".into(),
                    "links" => "link".into(),
                    "chosen" => "chosen option".into(),
                    "rejected" => "rejected option".into(),
                    "rejected_reason" | "rationale" => "reason".into(),
                    "withdrawn_reason" => "reason for withdrawing".into(),
                    other => other.replace('_', " "),
                };
                words_in(x, &format!("{at}, {name}"), out);
            }
        }
        _ => {}
    }
}

/// How a key begins, the least that follows, and whether that needs a digit: `sk-` alone also
/// begins ordinary words with hyphens.
const KEYS: &[(&str, usize, bool)] = &[
    ("ghp_", 30, false),
    ("gho_", 30, false),
    ("ghu_", 30, false),
    ("ghs_", 30, false),
    ("ghr_", 30, false),
    ("github_pat_", 30, false),
    ("glpat-", 18, false),
    ("npm_", 30, true),
    ("lin_api_", 20, false),
    ("lin_oauth_", 20, false),
    ("xoxa-", 10, true),
    ("xoxb-", 10, true),
    ("xoxp-", 10, true),
    ("xoxr-", 10, true),
    ("xoxs-", 10, true),
    ("xapp-", 10, true),
    ("AIza", 30, false),
    ("sk_live_", 16, false),
    ("sk_test_", 16, false),
    ("rk_live_", 16, false),
    ("whsec_", 20, false),
    ("SG.", 30, true),
    ("sk-", 20, true),
    ("rk_test_", 16, false),
    ("hf_", 30, true),
    ("dckr_pat_", 20, false),
    ("pypi-", 40, true),
    ("shpat_", 30, true),
    ("dop_v1_", 30, true),
    ("GOCSPX-", 20, false),
    ("hooks.slack.com/services/", 30, true),
    // Drafting Desk's own link to sign in with.
    ("#auth=", 16, true),
];

/// After a name that ends like this and a sign from [`after_name`] comes a key. In small letters.
const NAMES: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "api-key",
    "apikey",
    "access_key",
    "accesskey",
    "access-key",
    "secret_key",
    "secretkey",
    "private_key",
    "privatekey",
];

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}
fn run(b: &[u8], from: usize, ok: impl Fn(u8) -> bool) -> usize {
    from + b[from..].iter().take_while(|c| ok(**c)).count()
}
fn mixed(v: &str) -> bool {
    v.bytes().any(|c| c.is_ascii_digit()) && v.bytes().any(|c| c.is_ascii_alphabetic())
}
/// Made for a manual: a random key does not hold these by chance.
fn sample(v: &str) -> bool {
    let v = v.to_ascii_lowercase();
    ["example", "xxxx", "your", "placeholder", "changeme"]
        .iter()
        .any(|p| v.contains(p))
}
/// Written to show where a password goes, not one: `your-key-goes-here`. People choose
/// passwords, so every word has to be one of these, and not only a part of it.
fn placeholder(v: &str) -> bool {
    const SAYS_SO: &[&str] = &["your", "example", "placeholder", "changeme"];
    const BESIDE: &[&str] = &[
        "my", "the", "a", "db", "user", "api", "access", "secret", "private", "password", "passwd",
        "pass", "token", "key", "goes", "here", "value", "abc",
    ];
    // As AWS writes the keys in its manuals.
    if v.ends_with("EXAMPLE") || v.ends_with("EXAMPLEKEY") {
        return true;
    }
    let low = v.to_ascii_lowercase();
    let mut says_so = false;
    for word in low.split(|c: char| !c.is_ascii_alphanumeric()) {
        let word = word.trim_end_matches(|c: char| c.is_ascii_digit());
        let rest = SAYS_SO.iter().find_map(|w| word.strip_prefix(w));
        if let Some(rest) = rest {
            says_so = true;
            if !(rest.is_empty() || rest == "apikey" || BESIDE.contains(&rest)) {
                return false;
            }
        } else if word.len() >= 4 && word.bytes().all(|c| c == b'x') {
            says_so = true;
        } else if !(word.is_empty() || BESIDE.contains(&word)) {
            return false;
        }
    }
    says_so
}
/// The name of something that holds a password: `$DB_PASSWORD`, `${pass}`, `{password}`, or
/// stars. A password may begin with `$`, too.
fn stands_for_one(v: &str) -> bool {
    if v.is_empty() || v.bytes().all(|c| c == b'*') {
        return true;
    }
    if let Some(name) = v.strip_prefix("${").or_else(|| v.strip_prefix('{')) {
        return name.ends_with('}');
    }
    let Some(name) = v.strip_prefix('$') else {
        return false;
    };
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let upper = |c: u8| c.is_ascii_uppercase() || c == b'_';
    let lower = |c: u8| c.is_ascii_lowercase() || c == b'_';
    !name.is_empty()
        && (name.bytes().all(upper)
            || (name.bytes().all(lower)
                && ["pass", "pw", "secret", "token", "key"]
                    .iter()
                    .any(|w| name.contains(w))))
}

/// Where the value begins after a name that ends at `i`, and whether it is written as one: after
/// `=` or in quotes, and not in a sentence. `:`, `=`, `:=`, `==`, `=>`, or the next cell of a table.
fn after_name(b: &[u8], i: usize) -> Option<(usize, bool)> {
    let around = |c: u8| b"\"'`* ".contains(&c);
    let i = run(b, i, around);
    let signs = run(b, i, |c| b":=>|".contains(&c));
    let written = match &b[i..signs] {
        b":" | b"|" => false,
        b"=" | b":=" | b"==" | b"===" | b"=>" => true,
        _ => return None,
    };
    let from = run(b, signs, around);
    let quoted = b[signs..from].iter().any(|c| b"\"'".contains(c));
    Some((from, written || quoted))
}

/// Three groups of six with a digit and a capital letter, as macOS and iOS suggest a password.
/// Half of them would pass for words.
fn suggested_by_a_mac(v: &str) -> bool {
    let groups: Vec<&str> = v.split('-').collect();
    groups.len() == 3
        && groups
            .iter()
            .all(|g| g.len() == 6 && g.bytes().all(|c| c.is_ascii_alphanumeric()))
        && v.bytes().any(|c| c.is_ascii_digit())
        && v.bytes().any(|c| c.is_ascii_uppercase())
}

/// Several words and no key: a path, the name of something in code, and in a sentence also
/// `30-minutes-then-refresh`. A word is all small, all capital or `CamelCase`, and may end in
/// a few digits; what is made at random is not like that in every part.
fn words(v: &str, written: bool) -> bool {
    // Without the full stop after it.
    let v = v.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    if suggested_by_a_mac(v) {
        return false;
    }
    if written && !v.contains(['/', '.']) {
        return false;
    }
    let parts: Vec<&str> = v
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    parts.len() >= 2
        && parts.iter().all(|p| {
            let w = p.trim_end_matches(|c: char| c.is_ascii_digit());
            let capitals = w.bytes().filter(u8::is_ascii_uppercase).count();
            p.len() - w.len() <= 4
                && w.bytes().all(|c| c.is_ascii_alphabetic())
                && (capitals == w.len() || capitals * 3 <= w.len() || capitals <= 2)
        })
}

/// One thing found in a text, and where it begins and ends there.
struct Hit {
    what: What,
    value: String,
    from: usize,
    to: usize,
}

/// A private key without its line breaks, so that it is the same in every file. Its first line
/// alone would be the same for two keys.
fn private_key(text: &str) -> String {
    let end = ["-----END ", "\n\n"]
        .iter()
        .find_map(|e| text.find(e))
        .unwrap_or(text.len());
    text[..end]
        .replace("\\n", "")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "+/=".contains(*c))
        .collect()
}

/// What is in a text, in its order. All the marks looked for are ASCII, so every cut is between
/// characters.
fn in_text(text: &str) -> Vec<Hit> {
    let b = text.as_bytes();
    // The same length as the text, so that a place in one is a place in the other.
    let low = text.to_ascii_lowercase();
    // Where each begins, and where it ends. No two overlap.
    let mut out: BTreeMap<usize, (usize, What)> = BTreeMap::new();
    let mut add = |what: What, from: usize, to: usize| {
        let before = out.range(..to).next_back();
        if before.is_none_or(|(_, (end, _))| *end <= from) {
            out.insert(from, (to, what));
        }
    };
    // `_` may be around a key, for italics.
    let begins_here = |at: usize| at == 0 || !b[at - 1].is_ascii_alphanumeric();

    for (at, _) in text.match_indices("-----BEGIN ") {
        let line = &text[at..at + text[at..].find('\n').unwrap_or(text.len() - at)];
        // Its first line stands for all of it: the rest may be folded into one line.
        if let Some(n) = line.find("PRIVATE KEY") {
            add(What::PrivateKey, at, at + n + "PRIVATE KEY".len());
        }
    }
    for (begins, least, digit) in KEYS {
        for (at, _) in text.match_indices(begins) {
            if !begins_here(at) {
                continue;
            }
            let tail = at + begins.len();
            let end = run(b, tail, |c| {
                is_word(c)
                    || c == b'-'
                    || (*begins == "SG." && c == b'.')
                    || (begins.ends_with('/') && c == b'/')
            });
            let end = tail + text[tail..end].trim_end_matches('_').len();
            let v = &text[tail..end];
            if v.len() >= *least && (!digit || mixed(v)) && !sample(v) {
                add(What::AccessKey, at, end);
            }
        }
    }
    for begins in ["AKIA", "ASIA"] {
        for (at, _) in text.match_indices(begins) {
            let end = run(b, at, |c| c.is_ascii_alphanumeric());
            let v = &text[at..end];
            let plain = v
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            if begins_here(at) && v.len() == 20 && plain && !sample(v) {
                add(What::AccessKey, at, end);
            }
        }
    }
    // A signed web token: three parts, the first two of which are JSON.
    for (at, _) in text.match_indices("eyJ") {
        let end = run(b, at, |c| is_word(c) || c == b'-' || c == b'.');
        let v = &text[at..end];
        if begins_here(at) && v.len() >= 40 && v.contains(".eyJ") {
            add(What::AccessKey, at, end);
        }
    }
    // https://name:password@host. Without a password it is no mail address either.
    let mut users = Vec::new();
    for (at, _) in text.match_indices("://") {
        let from = at + 3;
        let end = run(b, from, |c| {
            c.is_ascii_graphic() && !br#"/?#"'<>()`"#.contains(&c)
        });
        let Some(host) = text[from..end].rfind('@') else {
            continue;
        };
        users.push(from + host);
        let user = &text[from..from + host];
        if let Some((_, pass)) = user.split_once(':') {
            if !stands_for_one(pass) && !placeholder(pass) {
                // With what follows it, or its end reads as a mail address.
                add(What::Password, from, end);
            }
        }
    }
    for name in NAMES {
        for (at, _) in low.match_indices(name) {
            let Some((mut i, written)) = after_name(b, at + name.len()) else {
                continue;
            };
            if low[i..].starts_with("bearer ") {
                i += 7;
            }
            let end = run(b, i, |c| is_word(c) || b"-+/=.~".contains(&c));
            let v = &text[i..end];
            if v.len() >= 16 && mixed(v) && !placeholder(v) && !words(v, written) {
                add(What::Password, i, end);
            }
        }
    }
    for (at, _) in low.match_indices("bearer ") {
        let end = run(b, at + 7, |c| is_word(c) || b"-+/=.~".contains(&c));
        let v = &text[at + 7..end];
        if v.len() >= 20 && mixed(v) && !placeholder(v) {
            add(What::AccessKey, at + 7, end);
        }
    }
    // `Authorization: Basic …` holds a name and a password.
    for (at, _) in low.match_indices("basic ") {
        let end = run(b, at + 6, |c| is_word(c) || b"-+/=".contains(&c));
        let v = &text[at + 6..end];
        let named = low[..at]
            .trim_end_matches(['"', '\'', '`', '*', ' ', ':', '=', '>'])
            .ends_with("authorization");
        // Not `Basic authentication`.
        let coded = v
            .bytes()
            .skip(1)
            .any(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if named && v.len() >= 8 && coded && !sample(v) {
            add(What::Password, at + 6, end);
        }
    }
    for (at, _) in text.match_indices('@') {
        let local = |c: u8| c.is_ascii_alphanumeric() || b"._%+-".contains(&c);
        let from = at - b[..at].iter().rev().take_while(|c| local(**c)).count();
        let end = run(b, at + 1, |c| {
            c.is_ascii_alphanumeric() || b".-".contains(&c)
        });
        let host = text[at + 1..end].trim_end_matches(['.', '-']);
        let end = at + 1 + host.len();
        let Some((_, last)) = host.rsplit_once('.') else {
            continue;
        };
        let real = from < at
            && last.len() >= 2
            && last.bytes().all(|c| c.is_ascii_alphabetic())
            && host.split('.').all(|p| !p.is_empty());
        if real && !users.contains(&at) && !harmless(text, from, at, end) {
            add(What::MailAddress, from, end);
        }
    }
    out.into_iter()
        .map(|(from, (to, what))| Hit {
            what,
            value: match what {
                What::PrivateKey => private_key(&text[from..]),
                _ => text[from..to].to_string(),
            },
            from,
            to,
        })
        .collect()
}

/// Looks like a mail address and gives nobody away: made for examples, the sender of a commit
/// line, the user of a repository's address, a picture's size (`icon@2x.png`), or code.
fn harmless(text: &str, from: usize, at: usize, end: usize) -> bool {
    let name = text[from..at].to_ascii_lowercase();
    let host = text[at + 1..end].to_ascii_lowercase();
    let within = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    // Kept free for examples and tests, for good (RFC 2606).
    if [
        "example.com",
        "example.net",
        "example.org",
        "example",
        "invalid",
        "localhost",
        "test",
    ]
    .iter()
    .any(|d| within(d))
    {
        return true;
    }
    // `this@Screen.close()`, and a version: `actions/checkout@v4.io`.
    if ["this", "super"].contains(&name.as_str()) && text[end..].starts_with('(') {
        return true;
    }
    let version = host
        .strip_prefix('v')
        .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()));
    if version && text[..from].ends_with('/') {
        return true;
    }
    if name == "git" && text[end..].starts_with([':', '/']) {
        return true;
    }
    if [
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif", ".heic", ".pdf",
    ]
    .iter()
    .any(|x| host.ends_with(x))
    {
        return true;
    }
    let line = text[..from].rfind('\n').map_or(0, |n| n + 1);
    let before = text[line..from]
        .trim_start_matches([' ', '>', '-', '*', '`'])
        .to_ascii_lowercase();
    name == "noreply"
        && (before.starts_with("co-authored-by:") || before.starts_with("signed-off-by:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn what(text: &str) -> Vec<What> {
        in_text(text).into_iter().map(|h| h.what).collect()
    }
    /// Put together here, so that no search for keys stops at this file.
    fn key(begins: &str, n: usize) -> String {
        format!("{begins}{}", "a1B2c3D4e5".repeat(6)[..n].to_owned())
    }

    #[test]
    fn keys_are_known_by_their_form() {
        for (begins, least, _) in KEYS {
            assert_eq!(
                what(&format!("use `{}`.", key(begins, 40))),
                [What::AccessKey],
                "{begins}"
            );
            assert_eq!(what(&key(begins, least - 1)), [], "{begins} too short");
            let italic = format!("_{}_", key(begins, 40));
            assert_eq!(what(&italic), [What::AccessKey], "{italic}");
        }
        let aws = format!("AKIA{}", "A1B2C3D4E5F6G7H8");
        assert_eq!(what(&format!("({aws})")), [What::AccessKey]);
        assert_eq!(what(&format!("{aws}X")), []);
        let jwt = format!("eyJ{0}.eyJ{0}.{0}", key("", 20));
        assert_eq!(what(&jwt), [What::AccessKey]);
        assert_eq!(
            what(&format!("Authorization: Bearer {}", key("", 24))),
            [What::AccessKey]
        );
        let pem = format!("-----BEGIN {} KEY-----\nabc", "RSA PRIVATE");
        assert_eq!(what(&pem), [What::PrivateKey]);
        assert_eq!(what("-----BEGIN PUBLIC KEY-----"), []);
    }

    /// Wherever its digit and its capital letter are.
    #[test]
    fn a_password_as_a_mac_suggests_it_is_never_taken_for_words() {
        for digit in 0..18 {
            for capital in (0..18).filter(|c| *c != digit) {
                let mut v = String::new();
                for (i, c) in "mgsjspjdebhqhlxnwi".chars().enumerate() {
                    if i == 6 || i == 12 {
                        v.push('-');
                    }
                    v.push(match i {
                        _ if i == digit => '9',
                        _ if i == capital => c.to_ascii_uppercase(),
                        _ => c,
                    });
                }
                for said in [
                    format!("The password: {v}."),
                    format!("password: `{v}`"),
                    format!("| password | {v} |"),
                    format!("password = \"{v}.\""),
                ] {
                    assert_eq!(what(&said), [What::Password], "{said}");
                }
            }
        }
        assert_eq!(
            what("DB_PASSWORD=correct-horse-battery-9."),
            [What::Password]
        );
    }

    /// By name, as the documents promise them: the list itself cannot miss what is taken out of it.
    #[test]
    fn the_services_that_are_promised_are_known() {
        let v = key("", 44);
        for begins in [
            "http://drafting-desk.localhost:7341/#auth=",
            "https://hooks.slack.com/services/T0A1/B0A1/",
            "ghp_",
            "github_pat_",
            "glpat-",
            "npm_",
            "lin_api_",
            "xoxb-",
            "AIza",
            "sk_live_",
            "rk_test_",
            "sk-ant-",
            "SG.",
            "hf_",
            "dckr_pat_",
            "pypi-",
            "shpat_",
            "dop_v1_",
            "GOCSPX-",
        ] {
            assert_eq!(what(&format!("{begins}{v}")), [What::AccessKey], "{begins}");
        }
    }

    #[test]
    fn a_name_that_says_password_or_key_gives_its_value_away() {
        let v = key("", 20);
        for said in [
            format!("DB_PASSWORD={v}"),
            format!("\"apiKey\": \"{v}\""),
            format!("**Secret:** `{v}`"),
            format!("token = {v}"),
            format!("postgres://app:{v}@db.internal.net/x"),
            "https://me:hunter2@host.net".into(),
            "https://me:$ecret@host.net".into(),
            "https://me:${unclosed@host.net".into(),
            "https://me:lookatyourself@host.net".into(),
            format!("\"SecretAccessKey\": \"{v}\""),
            format!("secretAccessKey = {v}"),
            format!("'password' => '{v}'"),
            format!("| DB password | {v} |"),
            format!("| **Token** | `{v}` |"),
            format!("Token := {v}"),
            "DB_PASSWORD=correct-horse-battery-9".into(),
            "password: 'correct-horse-battery-9'".into(),
            "Authorization: Basic bm9yYTpodW50ZXIy".into(),
            "\"Authorization\": \"Basic bm9yYTpodW50ZXIy\"".into(),
        ] {
            assert_eq!(what(&said), [What::Password], "{said}");
        }
        for fine in [
            "password: at least 16 characters",
            "Token: expires-after-30-minutes-of-rest is wrong"
                .split(':')
                .next()
                .unwrap(),
            "API_KEY=your-key-goes-here-1234",
            "https://user:$PASSWORD@host.net/",
            "https://user:$DB_PASS2@host.net/",
            "https://user:$password@host.net/",
            "https://user:${pass}@host.net/",
            "https://user:your-password@host.net/",
            "https://user:yourpassword@host.net/",
            "https://user:****@host.net/",
            "Token: crates/auth/oauth2/token.rs",
            "token = crates/auth/oauth2/token.rs",
            "password: users.password_hash_v2_column",
            "The access token: 30-minutes-then-refresh",
            "| token | crates/auth/OAuth2/token.rs |",
            "Token::from_str_v2_of_the_link",
            "Authorization: Basic authentication",
            "npm_config_registry_for_all_the_packages",
            "http://drafting-desk.localhost:7341/#auth=x",
            "tokens: 12345678901234567890a",
        ] {
            assert_eq!(what(fine), [], "{fine}");
        }
    }

    #[test]
    fn mail_addresses_except_the_ones_that_name_nobody() {
        for mail in [
            "nora@fields.com.au",
            "Ask <theo.marsh+desk@trams.org>.",
            "noreply@trams.org",
            "ä nora@fields.net ö",
            "hello@notexample.com",
            "nora@v4.io",
            "super@trams.com.au",
            "nora@trams.org(work)",
        ] {
            assert_eq!(what(mail), [What::MailAddress], "{mail}");
        }
        for fine in [
            "nora@example.com, theo@mail.example.org",
            "seed@portal.test",
            "Co-Authored-By: Claude <noreply@anthropic.com>",
            "> Signed-off-by: A <noreply@trams.org>",
            "git@github.com:trams/desk.git",
            "icon@2x.png",
            "package@1, vue@3.5.1, @scope/name, R-2@1",
            "@nora said so",
            "nora@example.net, nora@desk.example, nora@desk.invalid, nora@desk.localhost",
            "this@MainActivity.finish()",
            "super@MainActivity.finish()",
            "uses: actions/checkout@v4.io",
            "logo@2x.pdf",
        ] {
            assert_eq!(what(fine), [], "{fine}");
        }
    }

    /// In the file a new line is written as `\\n`, and that `n` would stick to the key.
    #[test]
    fn a_json_file_is_read_and_not_searched_as_it_is_escaped() {
        let title = format!("Two lines\n{}\nnora@trams.org", key("ghp_", 36));
        let file = serde_json::json!({ "items": [{ "ref": "R-1", "title": title }] }).to_string();
        let found = look(&[("package.json".into(), file)], &[]);
        assert_eq!(
            say(&found),
            "package.json, items, R-1, title: looks like an access key. package.json, items, R-1, title: looks like a mail address."
        );
        let found = look(
            &[
                ("a.md".into(), "nora@trams.org".into()),
                (
                    "package.json".into(),
                    serde_json::json!({ "x": "\nnora@trams.org" }).to_string(),
                ),
            ],
            &[],
        );
        assert_eq!(found.len(), 1, "one address, in two places: {found:?}");
    }

    fn found(text: &str) -> Vec<Finding> {
        look(&[("a.md".into(), text.into())], &[])
    }

    #[test]
    fn the_code_stands_for_exactly_what_was_found() {
        let a = key("ghp_", 36);
        let b = format!("{a}x");
        let one = code(&found(&a));
        assert_eq!(one.len(), 8);
        assert_eq!(one, code(&found(&format!("moved\n\n{a} and {a}"))));
        assert_ne!(one, code(&found(&b)), "another key in its place");
        assert_ne!(one, code(&found(&format!("{a} {b}"))), "one more");
        assert_eq!(
            code(&found(&format!("{a} {b}"))),
            code(&found(&format!("{b} {a}")))
        );
        // Two private keys begin with the same line.
        let pem = |body: &str| {
            let kind = "RSA PRIVATE";
            format!("-----BEGIN {kind} KEY-----\n{body}\n-----END {kind} KEY-----\n")
        };
        assert_ne!(
            code(&found(&pem("abc\ndef"))),
            code(&found(&pem("abc\ndeg")))
        );
        // And one is one, also where its lines are joined.
        let twice = found(&format!("{}{}", pem("abc\ndef"), pem("abc def")));
        assert_eq!(twice.len(), 1);
        assert!(!format!("{twice:?}").contains("def"), "{twice:?}");
    }

    #[test]
    fn a_place_never_shows_what_was_found() {
        let k = key("ghp_", 36);
        let pem = format!("-----BEGIN {} KEY-----\nabcdef", "PRIVATE");
        for name in [
            "ask nora@trams.org".to_string(),
            format!("ask {k}"),
            format!("ask {pem}"),
        ] {
            let record = [(
                format!("question {name}"),
                serde_json::json!({ "ref": name, "keys": [{ "ref": name, "text": name }] }),
            )];
            let said = say(&look(&[("a.md".into(), name.clone())], &record));
            assert!(said.starts_with("question ask …"), "{said}");
            for secret in ["nora", k.as_str(), "abcdef"] {
                assert!(!said.contains(secret), "{said}");
            }
        }
        // A name that is only a password because of what is said elsewhere.
        let v = key("", 20);
        let record = [(format!("question {v}"), format!("password: {v}").into())];
        let said = say(&look(&[("a.md".into(), format!("password: {v}"))], &record));
        assert_eq!(said, "question …: looks like a password or key.");
    }

    #[test]
    fn many_findings_are_looked_through_once() {
        let mails: String = (0..10_000).map(|n| format!("n{n}@trams.org\n")).collect();
        let took = |f: &dyn Fn()| {
            let begun = std::time::Instant::now();
            f();
            begun.elapsed()
        };
        let once = (0..5)
            .map(|_| took(&|| drop(std::hint::black_box(in_text(&mails)))))
            .max()
            .unwrap();
        let all = took(&|| {
            let record = [("R-1".to_string(), mails.clone().into())];
            assert_eq!(
                look(&[("a.md".into(), mails.clone())], &record).len(),
                10_000
            );
        });
        // Searched again for each one, it would be 10,000 times.
        assert!(all < once * 1000, "{all:?}, and once {once:?}");
    }

    #[test]
    fn a_line_is_counted_from_the_top() {
        let all = found("a\nnora@trams.org\n\ntheo@trams.org ada@trams.org");
        let places: Vec<&str> = all.iter().map(|f| f.places[0].as_str()).collect();
        assert_eq!(places, ["a.md, line 2", "a.md, line 4", "a.md, line 4"]);
    }

    #[test]
    fn only_the_count_is_said_without_places() {
        let f = |what| Finding {
            what,
            places: vec!["R-4, quote".into()],
            value: Hidden(String::new()),
        };
        assert_eq!(count(&[f(What::AccessKey)]), "1 possible key");
        assert_eq!(
            count(&[
                f(What::Password),
                f(What::MailAddress),
                f(What::PrivateKey),
                f(What::MailAddress)
            ]),
            "2 possible keys and 2 possible mail addresses"
        );
        assert_eq!(
            say(&[f(What::AccessKey)]),
            "R-4, quote: looks like an access key."
        );
    }
}

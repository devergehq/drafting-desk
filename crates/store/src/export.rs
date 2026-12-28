//! Writing a package to disk, and checking one that is already there.
//!
//! A package is `docs/desk/<slug>/` in the target repository:
//!
//! ```text
//! docs/desk/<slug>/
//!   README.md          overview, deviations, trace matrix, contents
//!   pr-section.md      the one-screen section for the PR description
//!   requirements.md    every requirement, with its source and amendments
//!   sheets/S-1.md      one per sheet, Mermaid fenced
//!   decisions/D-1.md   one per decision, chosen and rejected options
//!   package.json       the manifest: items, statuses, and a sha256 per file
//! ```
//!
//! Every path is built from the session slug and item refs, which the store generates,
//! never from titles. The slug is checked again here rather than trusted.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Result, StoreError};
use crate::findings::{self, Finding};
use crate::folder::Folder;
use crate::model::*;
use crate::render;
use crate::util::{is_valid_slug, json_said_once, now, sha256_hex};

pub const MANIFEST_SCHEMA: &str = "drafting-desk/package@1";
pub const SOLUTION_SCHEMA: &str = "drafting-desk/solution@1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestItem {
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: String,
    pub title: String,
    pub status: Status,
    /// What a confirmation of this item is bound to.
    pub content_hash: String,
    /// Requirements this item answers, as `R-n@revision`.
    pub answers: Vec<String>,
    pub file: Option<String>,
}

/// The machine-readable half of a package. This is the seam Review Desk reads: it says
/// which requirements exist, what answers each, what the developer confirmed, and the
/// hash of every file so that a package edited after export can be told apart.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: String,
    pub tool: String,
    pub session: ManifestSession,
    pub exported_at: String,
    pub unconfirmed: bool,
    pub coverage: ManifestCoverage,
    pub items: Vec<ManifestItem>,
    /// sha256 over session, unconfirmed, coverage and items. Also written into
    /// README.md, whose own hash is listed in `files`. Versions before 0.18.0 check only this.
    pub digest: String,
    /// [`package_digest`]. Packages from before 0.18.0 have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_digest: Option<String>,
    pub files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestSession {
    pub slug: String,
    pub title: String,
    pub source_kind: String,
    pub source_ref: Option<String>,
    pub tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestCoverage {
    pub total: usize,
    pub covered: usize,
    pub gaps: Vec<String>,
    pub proposed: usize,
    pub needs_reconfirm: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportReport {
    pub dir: PathBuf,
    pub files: Vec<String>,
    pub unconfirmed: bool,
    pub gaps: Vec<String>,
    /// That the ticket's own text was left out, and how to add it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// What looks like a key or a mail address and was let through, with its places.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub accepted: Vec<Finding>,
}

/// What the caller decides about an export.
#[derive(Debug, Clone, Default)]
pub struct ExportOptions {
    /// Put the ticket's own text in. It may hold what was never meant for a repository.
    pub with_source: bool,
    /// The code of the findings that the developer lets through, from the refusal that named
    /// them. Anything else still stops the export.
    pub accept_findings: Option<String>,
    /// Go through a link at `docs`, `docs/desk` or the package's own name, as a person's own
    /// command does. Without it, such a link is refused.
    pub follow_links: bool,
}

/// [`export_with`], without the ticket's text, with nothing let through, and through no link.
pub fn export(pkg: &Package, repo: &Path) -> Result<ExportReport> {
    export_with(pkg, repo, ExportOptions::default())
}

/// Write `pkg` into `<repo>/docs/desk/<slug>/`, replacing whatever was there.
///
/// The package is written to a sibling temporary directory and swapped in, so a reader
/// never sees half an export, and files from an earlier export that no longer exist
/// (a withdrawn sheet, say) do not linger.
///
/// Everything is looked through for keys and mail addresses first. If there are any, nothing is
/// written, and an earlier export stays as it is.
pub fn export_with(pkg: &Package, repo: &Path, options: ExportOptions) -> Result<ExportReport> {
    if !repo.is_dir() {
        return Err(StoreError::Invalid(format!(
            "{} is not a directory",
            repo.display()
        )));
    }
    export_into(pkg, &Folder::open(repo)?, options)
}

/// The same, into a folder that the caller has opened and looked at.
pub fn export_into(pkg: &Package, repo: &Folder, options: ExportOptions) -> Result<ExportReport> {
    export_while(pkg, repo, options, |_| {})
}

/// The steps between which another program can put something else at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The files are ready, and the folder that they go into is not open yet.
    Ready,
    /// That folder is open.
    Opened,
    /// The files are written beside the place where they go.
    Written,
    /// The package is in its place, and the one before it is not deleted yet.
    Swapped,
}

/// A repository to export into.
pub(crate) enum Repo<'a> {
    /// By its path. Links are followed, and it is made if it is not there.
    Named(&'a Path),
    /// Opened by the caller. No link in it is followed.
    Opened(&'a Folder),
}

/// Where a package or a project export goes: `docs/<within>/<name>` of the repository.
pub(crate) struct Place<'a> {
    pub repo: &'a Folder,
    /// `desk` or `solution`.
    pub within: &'a str,
    pub name: &'a str,
    /// See [`ExportOptions::follow_links`].
    pub follow_links: bool,
}

impl Place<'_> {
    fn parent(&self) -> PathBuf {
        self.repo.path().join("docs").join(self.within)
    }

    /// `docs/<within>`. It is opened once, and all writing and deleting is done in the folder that
    /// was opened.
    fn open(&self) -> Result<Folder> {
        if self.follow_links {
            fs::create_dir_all(self.parent())?;
            return Ok(Folder::open(&self.parent())?);
        }
        self.repo.below("docs")?.below(self.within)
    }

    /// Whether `docs/<within>` is still the folder that was written in.
    fn is_still(&self, folder: &Folder) -> Result<bool> {
        let now = if self.follow_links {
            Folder::open(&self.parent())?
        } else {
            Folder::open(self.repo.path())?
                .existing("docs")?
                .existing(self.within)?
        };
        now.is(folder)
    }
}

/// The same, and a test can do something in between.
fn export_while(
    pkg: &Package,
    repo: &Folder,
    options: ExportOptions,
    at: impl FnMut(Step),
) -> Result<ExportReport> {
    let slug = &pkg.session.slug;
    if !is_valid_slug(slug) {
        return Err(StoreError::Invalid(format!(
            "refusing to export to unsafe slug `{slug}`"
        )));
    }
    let record = record_of(pkg, "", options.with_source);
    let (files, accepted) = checked(options.accept_findings.as_deref(), &record, |accepted| {
        package_files(pkg, options.with_source, accepted)
    })?;
    let place = Place {
        repo,
        within: "desk",
        name: slug,
        follow_links: options.follow_links,
    };
    let dir = put(&place, &files, at)?;

    let c = &pkg.coverage;
    Ok(ExportReport {
        dir,
        files: files.into_iter().map(|(path, _)| path).collect(),
        unconfirmed: c.unconfirmed(),
        gaps: c.gaps.clone(),
        source: (!options.with_source && !pkg.session.source_text.trim().is_empty())
            .then(|| render::source_left_out(&pkg.session)),
        accepted,
    })
}

/// Write the files into a new folder and put it in its place. What was there before is deleted
/// after that, and stays if anything goes wrong. A test can do something in between.
pub(crate) fn put(
    place: &Place,
    files: &[(String, String)],
    mut at: impl FnMut(Step),
) -> Result<PathBuf> {
    let slug = place.name;
    at(Step::Ready);
    let desk = place.open()?;
    // Anything but a folder in the package's place stays. Only a link that leads somewhere may be
    // replaced, and only by who follows links.
    if !(place.follow_links && desk.has_link(slug)?) {
        desk.has_folder(slug)?;
    } else if !desk.has(slug) {
        return Err(StoreError::Invalid(format!(
            "`{}` is a link that leads nowhere, so nothing was written",
            place.parent().join(slug).display()
        )));
    }
    at(Step::Opened);
    let staging = format!(".{slug}.staging-{}", std::process::id());
    desk.remove(staging.as_ref())?;
    // Whatever goes wrong while writing, no staging directory is left in the repo.
    let written = desk.make(&staging).and_then(|new| {
        new.write(files)?;
        Ok(new)
    });
    let new = match written {
        Ok(new) => new,
        Err(e) => {
            let _ = desk.remove(staging.as_ref());
            return Err(e);
        }
    };
    at(Step::Written);

    let dir = place.parent().join(slug);
    let moved = || {
        StoreError::Invalid(format!(
            "another program moved a folder on the way to `{}` while the package was written, so \
             it is not there. Look what is there now, and export again",
            dir.display()
        ))
    };
    let is_new = |name: &str| {
        let there = desk.existing(name).and_then(|there| there.is(&new));
        there.unwrap_or(false)
    };
    // Swap in. If the second rename fails, or moves something else than what was written, the
    // previous package is put back.
    let old = format!(".{slug}.old-{}", std::process::id());
    let had_previous = desk.holds(slug)?;
    if had_previous {
        if let Err(e) = desk.rename(slug, &old) {
            let _ = desk.remove(staging.as_ref());
            return Err(e);
        }
    }
    let swapped = desk.rename(&staging, slug).and_then(|()| {
        if is_new(slug) {
            return Ok(());
        }
        // Not ours, so it is not deleted.
        desk.rename(slug, &staging)?;
        Err(moved())
    });
    if let Err(e) = swapped {
        if had_previous {
            let _ = desk.rename(&old, slug);
        }
        if is_new(&staging) {
            let _ = desk.remove(staging.as_ref());
        }
        return Err(e);
    }
    at(Step::Swapped);
    if had_previous {
        desk.remove(old.as_ref())?;
    }
    if !is_new(slug) || !place.is_still(&desk).unwrap_or(false) {
        return Err(moved());
    }
    Ok(dir)
}

/// The part of the manifest a reader acts on: who, what, and how far it is agreed.
#[derive(Serialize)]
struct DigestInput<'a> {
    session: &'a ManifestSession,
    unconfirmed: bool,
    coverage: &'a ManifestCoverage,
    items: &'a [ManifestItem],
}

fn manifest_digest(
    session: &ManifestSession,
    unconfirmed: bool,
    coverage: &ManifestCoverage,
    items: &[ManifestItem],
) -> Result<String> {
    let json = serde_json::to_string(&DigestInput {
        session,
        unconfirmed,
        coverage,
        items,
    })?;
    Ok(sha256_hex(json.as_bytes()))
}

const DIGEST_MARKER: &str = "<!-- drafting-desk manifest-digest: ";
const PACKAGE_DIGEST_MARKER: &str = "<!-- drafting-desk package-digest: ";

/// sha256 over all of package.json, the list of files included, but not over the digest itself.
/// The README carries the digest, so its entry counts with the hash of `readme`: the README as it
/// is without its last line.
fn package_digest(package: &serde_json::Value, readme: &str) -> String {
    let mut covered = package.clone();
    if let Some(all) = covered.as_object_mut() {
        all.remove("package_digest");
    }
    if let Some(files) = covered["files"].as_array_mut() {
        for entry in files.iter_mut().filter(|f| f["path"] == "README.md") {
            entry["sha256"] = sha256_hex(readme.as_bytes()).into();
        }
    }
    sha256_hex(covered.to_string().as_bytes())
}

/// A README without its last line, and the digest on that line.
fn sealed(readme: &str) -> Option<(&str, &str)> {
    let (text, last) = readme.split_at(readme.rfind(PACKAGE_DIGEST_MARKER)?);
    let digest = last
        .strip_prefix(PACKAGE_DIGEST_MARKER)?
        .strip_suffix(" -->\n")?;
    Some((text, digest))
}

/// Whether the version that wrote an export writes the digest: 0.18.0 and later. An export that
/// does not name its version is not taken for an older one.
fn writes_package_digest(tool: Option<&str>) -> bool {
    let version = || {
        let mut parts = tool?.strip_prefix("drafting-desk ")?.split('.');
        let mut next = || parts.next()?.parse::<u64>().ok();
        Some((next()?, next()?))
    };
    version().is_none_or(|v| v >= (0, 18))
}

pub(crate) fn listing(files: &Files) -> Vec<ManifestFile> {
    files
        .iter()
        .map(|(path, text)| ManifestFile {
            path: path.clone(),
            sha256: sha256_hex(text.as_bytes()),
        })
        .collect()
}

/// Write the digest of `package`, which lists `files`, into the README. Gives the digest and the
/// list with the README's new hash, for package.json.
pub(crate) fn seal(
    package: &serde_json::Value,
    files: &mut Files,
) -> Result<(String, Vec<ManifestFile>)> {
    let (_, readme) = files
        .iter_mut()
        .find(|(path, _)| path == "README.md")
        .ok_or_else(|| StoreError::Invalid("an export needs a README.md".into()))?;
    if !readme.ends_with('\n') {
        readme.push('\n');
    }
    let digest = package_digest(package, readme);
    readme.push_str(&format!("{PACKAGE_DIGEST_MARKER}{digest} -->\n"));
    Ok((digest, listing(files)))
}

/// What an export writes: each file's path and its text.
pub(crate) type Files = Vec<(String, String)>;

/// Make the files, look through them, and make them again saying how much was let through.
/// Nothing is written here, and nothing may be when this refuses.
pub(crate) fn checked(
    accept: Option<&str>,
    record: &[(String, serde_json::Value)],
    files: impl Fn(Option<&str>) -> Result<Files>,
) -> Result<(Files, Vec<Finding>)> {
    let made = files(None)?;
    let found = findings::look(&made, record);
    if found.is_empty() {
        return Ok((made, found));
    }
    let code = findings::code(&found);
    let accept = accept.map(str::trim);
    if accept != Some(code.as_str()) {
        let other = accept.map_or(String::new(), |a| {
            format!("`{a}` was for other findings than these. ")
        });
        return Err(StoreError::Findings {
            found: format!("{other}{}", findings::say(&found)),
            code,
        });
    }
    Ok((files(Some(&findings::count(&found)))?, found))
}

/// Where a package's words come from, by the names a reader knows: `R-4`, not a line in a file.
/// The ticket's own text is only in it when it is exported, too.
pub(crate) fn record_of(
    pkg: &Package,
    before: &str,
    with_source: bool,
) -> Vec<(String, serde_json::Value)> {
    let mut session = serde_json::json!({
        "title": pkg.session.title,
        "source_ref": pkg.session.source_ref,
    });
    if with_source {
        session["source_text"] = pkg.session.source_text.clone().into();
    }
    let mut out = vec![(format!("{before}session"), session)];
    let mut add = |name: &str, item: serde_json::Result<serde_json::Value>| {
        out.push((format!("{before}{name}"), item.unwrap_or_default()));
    };
    for r in &pkg.requirements {
        add(&r.reference, serde_json::to_value(r));
    }
    for s in &pkg.sheets {
        add(&s.reference, serde_json::to_value(s));
    }
    for d in &pkg.decisions {
        add(&d.reference, serde_json::to_value(d));
    }
    out
}

/// Every file of a package, `package.json` last.
fn package_files(pkg: &Package, with_source: bool, accepted: Option<&str>) -> Result<Files> {
    let flat = render::single_line(pkg);
    let pkg = &flat;
    let slug = &pkg.session.slug;

    let answers = |links: &[Link]| -> Vec<String> {
        links
            .iter()
            .map(|l| format!("{}@{}", l.requirement, l.requirement_revision))
            .collect()
    };
    let mut items = Vec::new();
    for r in &pkg.requirements {
        items.push(ManifestItem {
            reference: r.reference.clone(),
            kind: "requirement".into(),
            title: r.text.clone(),
            status: r.status,
            content_hash: r.content_hash.clone(),
            answers: Vec::new(),
            file: Some("requirements.md".into()),
        });
    }
    for s in &pkg.sheets {
        items.push(ManifestItem {
            reference: s.reference.clone(),
            kind: "sheet".into(),
            title: s.title.clone(),
            status: s.status,
            content_hash: s.content_hash.clone(),
            answers: answers(&s.links),
            file: Some(format!("sheets/{}.md", s.reference)),
        });
    }
    for d in &pkg.decisions {
        items.push(ManifestItem {
            reference: d.reference.clone(),
            kind: "decision".into(),
            title: d.title.clone(),
            status: d.status,
            content_hash: d.content_hash.clone(),
            answers: answers(&d.links),
            file: Some(format!("decisions/{}.md", d.reference)),
        });
    }
    let c = &pkg.coverage;
    let session = ManifestSession {
        slug: slug.clone(),
        title: pkg.session.title.clone(),
        source_kind: pkg.session.source_kind.as_str().into(),
        source_ref: pkg.session.source_ref.clone(),
        tier: pkg.session.tier.as_str().into(),
    };
    let coverage = ManifestCoverage {
        total: c.total,
        covered: c.covered,
        gaps: c.gaps.clone(),
        proposed: c.proposed,
        needs_reconfirm: c.needs_reconfirm,
    };
    let digest = manifest_digest(&session, c.unconfirmed(), &coverage, &items)?;

    // The README carries the digest, and the README's own hash is in the manifest, so
    // editing a status or the `unconfirmed` flag in package.json alone fails verify.
    let mut files: Vec<(String, String)> = vec![
        (
            "README.md".into(),
            format!(
                "{}\n{DIGEST_MARKER}{digest} -->\n",
                render::readme(pkg, with_source, accepted)
            ),
        ),
        ("pr-section.md".into(), render::pr_section(pkg, accepted)),
        ("requirements.md".into(), render::requirements(pkg)),
    ];
    for s in &pkg.sheets {
        files.push((format!("sheets/{}.md", s.reference), render::sheet(s)));
    }
    for d in &pkg.decisions {
        files.push((format!("decisions/{}.md", d.reference), render::decision(d)));
    }

    let mut manifest = Manifest {
        schema: MANIFEST_SCHEMA.into(),
        tool: format!("drafting-desk {}", env!("CARGO_PKG_VERSION")),
        session,
        exported_at: now(),
        unconfirmed: c.unconfirmed(),
        coverage,
        items,
        digest,
        package_digest: None,
        files: listing(&files),
    };
    let (digest, listed) = seal(&serde_json::to_value(&manifest)?, &mut files)?;
    manifest.package_digest = Some(digest);
    manifest.files = listed;
    files.push((
        "package.json".into(),
        serde_json::to_string_pretty(&manifest)? + "\n",
    ));
    Ok(files)
}

/// Which export was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportKind {
    /// A session's package, `docs/desk/<slug>/`.
    Package,
    /// A project's solution document, `docs/solution/<slug>/`.
    Project,
}

/// How much of package.json could be checked. Exports of earlier versions carry less.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ManifestChecked {
    Full,
    /// Everything but the list of files: a package from before 0.18.0.
    Part,
    /// Nothing: a project export from before 0.18.0. Never `ok`.
    None,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifyReport {
    pub ok: bool,
    pub kind: ExportKind,
    pub dir: PathBuf,
    /// Listed in the manifest, contents changed.
    pub modified: Vec<String>,
    /// Listed in the manifest, not on disk.
    pub missing: Vec<String>,
    /// On disk, in any folder, not listed in the manifest.
    pub unexpected: Vec<String>,
    /// Links to a file or a folder. An export writes none, and what one leads to can change.
    pub links: Vec<String>,
    /// package.json no longer matches what was exported, as far as it could be checked.
    pub manifest_modified: bool,
    pub manifest_checked: ManifestChecked,
    /// What could not be checked, and what to do about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Only a session's package says this in its package.json.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unconfirmed: Option<bool>,
}

/// What a path in a package is. Only a plain file is read: a link leads elsewhere, and reading a
/// pipe or a device may never end.
#[derive(Clone, Copy, PartialEq)]
enum Entry {
    File,
    Link,
    Other,
}

impl From<fs::FileType> for Entry {
    fn from(t: fs::FileType) -> Self {
        if t.is_symlink() {
            Entry::Link
        } else if t.is_file() {
            Entry::File
        } else {
            Entry::Other
        }
    }
}

/// Every path below `dir` that is no folder, at any depth, and what it is. A link is not
/// followed. A folder that cannot be read is an error: nobody would know what is in it.
fn everything_in(dir: &Path) -> Result<HashMap<String, Entry>> {
    let cannot = |at: &Path, e: std::io::Error| {
        StoreError::Invalid(format!("cannot read {}: {e}", at.display()))
    };
    let mut found = HashMap::new();
    let mut folders = vec![(dir.to_path_buf(), String::new())];
    while let Some((at, name)) = folders.pop() {
        for e in fs::read_dir(&at).map_err(|e| cannot(&at, e))? {
            let e = e.map_err(|e| cannot(&at, e))?;
            // Of the entry itself, not of what a link leads to.
            let kind = e.file_type().map_err(|err| cannot(&e.path(), err))?;
            let path = format!("{name}{}", e.file_name().to_string_lossy());
            if kind.is_dir() {
                folders.push((e.path(), path + "/"));
            } else {
                found.insert(path, kind.into());
            }
        }
    }
    Ok(found)
}

/// Check that a package or a project export on disk is exactly what was exported.
pub fn verify(dir: &Path) -> Result<VerifyReport> {
    let listing = dir.join("package.json");
    let unreadable = |e: std::io::Error| {
        StoreError::Invalid(format!(
            "no readable package.json in {}: {e}",
            dir.display()
        ))
    };
    // Of the entry itself, as in `everything_in`.
    let kind = fs::symlink_metadata(&listing).map_err(unreadable)?;
    if Entry::from(kind.file_type()) != Entry::File {
        return Err(StoreError::Invalid(format!(
            "package.json in {} is a link or no plain file. Nothing was checked.",
            dir.display()
        )));
    }
    let raw = fs::read_to_string(&listing).map_err(unreadable)?;
    let package = json_said_once(&raw)?;
    let (kind, manifest) = match package["schema"].as_str() {
        Some(MANIFEST_SCHEMA) => (
            ExportKind::Package,
            Some(serde_json::from_str::<Manifest>(&raw)?),
        ),
        Some(SOLUTION_SCHEMA) => (ExportKind::Project, None),
        other => {
            return Err(StoreError::Invalid(format!(
                "unknown manifest schema `{}`",
                other.unwrap_or_default()
            )))
        }
    };
    let listed_files: Vec<ManifestFile> = serde_json::from_value(package["files"].clone())?;
    let found = everything_in(dir)?;
    let mut modified = Vec::new();
    let mut missing = Vec::new();
    for f in &listed_files {
        if f.path.contains("..") || Path::new(&f.path).is_absolute() {
            return Err(StoreError::Invalid(format!(
                "manifest lists an unsafe path `{}`",
                f.path
            )));
        }
        match found.get(&f.path) {
            Some(Entry::File) => match fs::read(dir.join(&f.path)) {
                Ok(bytes) if sha256_hex(&bytes) == f.sha256 => {}
                Ok(_) => modified.push(f.path.clone()),
                Err(_) => missing.push(f.path.clone()),
            },
            // Named with the links.
            Some(Entry::Link) => {}
            Some(Entry::Other) => modified.push(f.path.clone()),
            // Also what lies behind a link to a folder: that is not in the package.
            None => missing.push(f.path.clone()),
        }
    }
    let listed: HashSet<&str> = listed_files.iter().map(|f| f.path.as_str()).collect();
    let (mut links, mut unexpected) = (Vec::new(), Vec::new());
    for (path, entry) in &found {
        if *entry == Entry::Link {
            links.push(path.clone());
        } else if path != "package.json" && !listed.contains(path.as_str()) {
            unexpected.push(path.clone());
        }
    }
    links.sort();
    unexpected.sort();
    let readme = (found.get("README.md") == Some(&Entry::File))
        .then(|| fs::read_to_string(dir.join("README.md")).ok())
        .flatten()
        .unwrap_or_default();
    let in_readme = |marker: &str| {
        readme.lines().rev().find_map(|l| {
            l.strip_prefix(marker)
                .map(|d| d.trim_end_matches(" -->").to_string())
        })
    };
    let mut manifest_modified = false;
    if let Some(m) = &manifest {
        let now = manifest_digest(&m.session, m.unconfirmed, &m.coverage, &m.items)?;
        manifest_modified = now != m.digest || in_readme(DIGEST_MARKER) != Some(now);
    }
    // Only an export with the digest in neither place, from a version that wrote none, is an
    // older one. Otherwise somebody took it out.
    let said = package.get("package_digest");
    let written = writes_package_digest(package["tool"].as_str());
    let (manifest_checked, note) =
        if said.is_some() || in_readme(PACKAGE_DIGEST_MARKER).is_some() || written {
            manifest_modified |= !sealed(&readme).is_some_and(|(text, carried)| {
                let now = package_digest(&package, text);
                carried == now && said.and_then(|d| d.as_str()) == Some(now.as_str())
            });
            (ManifestChecked::Full, None)
        } else if kind == ExportKind::Package {
            (ManifestChecked::Part, Some(older_note(kind, &package)))
        } else {
            (ManifestChecked::None, Some(older_note(kind, &package)))
        };
    Ok(VerifyReport {
        ok: modified.is_empty()
            && missing.is_empty()
            && unexpected.is_empty()
            && links.is_empty()
            && !manifest_modified
            && manifest_checked != ManifestChecked::None,
        kind,
        manifest_modified,
        manifest_checked,
        note,
        dir: dir.to_path_buf(),
        modified,
        missing,
        unexpected,
        links,
        unconfirmed: manifest.map(|m| m.unconfirmed),
    })
}

/// What `verify` says about an export from before 0.18.0, with the command for a new one. The
/// name comes from a file that anybody may have edited, so only a plain one goes into the command.
fn older_note(kind: ExportKind, package: &serde_json::Value) -> String {
    let of = match kind {
        ExportKind::Package => "session",
        ExportKind::Project => "project",
    };
    let slug = package[of]["slug"]
        .as_str()
        .filter(|s| is_valid_slug(s))
        .unwrap_or("<slug>");
    match kind {
        ExportKind::Package => format!(
            "This package was exported before 0.18.0. A file that was added and also entered in \
             package.json is not noticed. For the full check, export it again. In the root of the \
             repository, run: drafting-desk export --session {slug}"
        ),
        ExportKind::Project => format!(
            "This project was exported before 0.18.0. That does not mean that something was \
             changed: it cannot be shown for package.json, so this check cannot pass. The files \
             were compared with its list. For the full check, export the project again. In the \
             root of the repository, run: drafting-desk project export {slug}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::{NewSession, Store};

    fn a_package(dir: &Path) -> Package {
        let mut store = Store::open(&dir.join("desk.db")).unwrap();
        let new = NewSession {
            title: "Oven times".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: Tier::Lite,
            area: None,
        };
        let slug = store.create_session(new).unwrap().slug;
        store.package(&slug).unwrap()
    }

    fn all_in(dir: &Path) -> Vec<(PathBuf, String)> {
        let mut all = Vec::new();
        for entry in fs::read_dir(dir).unwrap() {
            let at = entry.unwrap().path();
            if at.is_dir() {
                all.push((at.clone(), String::new()));
                all.extend(all_in(&at));
            } else {
                all.push((at.clone(), fs::read_to_string(&at).unwrap()));
            }
        }
        all.sort();
        all
    }

    /// The three ways to write: the agent tool, the command `export` and `project export`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Way {
        Tool,
        Command,
        Project,
    }

    impl Way {
        fn write(
            self,
            (store, pkg): &(Store, Package),
            repo: &Path,
            at: impl FnMut(Step),
        ) -> Result<PathBuf> {
            if self == Way::Project {
                let done = store.export_project_while("trams", Repo::Named(repo), None, at);
                return done.map(|done| done.dir);
            }
            let options = ExportOptions {
                follow_links: self == Way::Command,
                ..Default::default()
            };
            let open = Folder::open(repo).unwrap();
            export_while(pkg, &open, options, at).map(|done| done.dir)
        }
    }

    /// Another program moves a folder away and puts a link to another one in its place.
    #[test]
    fn a_folder_exchanged_while_writing_changes_nothing_outside() {
        let steps = [Step::Ready, Step::Opened, Step::Written, Step::Swapped];
        for way in [Way::Tool, Way::Command, Way::Project] {
            for step in steps {
                // A link that is there before the folder is opened is one that a person may have.
                if way != Way::Tool && step == Step::Ready {
                    continue;
                }
                // How many folders it is above the package.
                for above in 0..4 {
                    let dir = tempfile::tempdir().unwrap();
                    let root = dir.path().canonicalize().unwrap();
                    let mut store = Store::open(&root.join("project.db")).unwrap();
                    store.create_project("trams", "Trams", "", "").unwrap();
                    let from = (store, a_package(&root));
                    let repo = root.join("repo");
                    fs::create_dir(&repo).unwrap();
                    // One from before, so that something is moved and deleted.
                    let before = way.write(&from, &repo, |_| {}).unwrap();
                    let place = before.ancestors().nth(above).unwrap().to_path_buf();
                    let what = format!("{} at {step:?}, {way:?}", place.display());

                    // What a path would find behind the link looks the same.
                    let away = root.join("away");
                    let keep = away.join(before.strip_prefix(&place).unwrap());
                    fs::create_dir_all(&keep).unwrap();
                    fs::write(keep.join("keep.md"), "not yours").unwrap();
                    let was = all_in(&away);

                    let mut reached = false;
                    let got = way.write(&from, &repo, |now| {
                        if now == step {
                            reached = true;
                            fs::rename(&place, root.join("moved")).unwrap();
                            symlink(&away, &place).unwrap();
                        }
                    });
                    assert!(reached, "{what}");
                    assert_eq!(all_in(&away), was, "{what}");
                    // It never says that the package is where it is not. A link in the package's
                    // own place, put there in time, is replaced with the package.
                    let replaced = place == before && [Step::Opened, Step::Written].contains(&step);
                    assert_eq!(got.is_ok(), replaced, "{what}");
                    // The folder that was written in, wherever it is now.
                    let parent = match before.parent().unwrap().strip_prefix(&place) {
                        Ok(below) => root.join("moved").join(below),
                        Err(_) => before.parent().unwrap().to_path_buf(),
                    };
                    let left = all_in(&parent).into_iter().filter(|(at, _)| {
                        let name = at.file_name().unwrap().to_string_lossy();
                        name.starts_with('.')
                    });
                    assert_eq!(left.count(), 0, "{what}");
                }
            }
        }
    }

    /// The same with the folder that the files were written into, before it goes to its place.
    #[test]
    fn only_the_folder_that_was_written_goes_to_the_packages_place() {
        for link in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let pkg = a_package(&root);
            let repo = root.join("repo");
            fs::create_dir(&repo).unwrap();
            let package = export(&pkg, &repo).unwrap().dir;
            let away = root.join("away");
            fs::create_dir(&away).unwrap();
            fs::write(away.join("keep.md"), "not yours").unwrap();
            let slug = &pkg.session.slug;
            let staging = package.with_file_name(format!(".{slug}.staging-{}", std::process::id()));

            let open = Folder::open(&repo).unwrap();
            let got = export_while(&pkg, &open, ExportOptions::default(), |now| {
                if now == Step::Written {
                    fs::rename(&staging, root.join("moved")).unwrap();
                    if link {
                        symlink(&away, &staging).unwrap();
                    } else {
                        fs::rename(&away, &staging).unwrap();
                    }
                }
            });
            assert!(got.is_err(), "link {link}");
            // The package from before is back, and the other program's files are all there.
            assert!(!package.is_symlink() && verify(&package).unwrap().ok);
            let kept = fs::read_to_string(staging.join("keep.md")).unwrap();
            assert_eq!(kept, "not yours", "link {link}");
        }
    }
}

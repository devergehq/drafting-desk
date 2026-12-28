//! The package on disk: what export writes, and what verify catches.

use std::fs;
use std::path::Path;

use drafting_desk_store::export::{
    export, export_with, verify, ExportKind, ExportOptions, Manifest, ManifestChecked,
};
use drafting_desk_store::*;

fn filled_store() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Snooze a finding".into(),
            source_kind: SourceKind::Ticket,
            source_ref: Some("DEV-1290".into()),
            source_text: "Reviewers want to set a finding aside.".into(),
            tier: Tier::Full,
            area: None,
        })
        .unwrap()
        .slug;
    let r1 = s
        .add_requirement(
            &slug,
            NewRequirement {
                kind: RequirementKind::Criterion,
                origin: Origin::Ticket,
                source_quote: Some("author or reviewer can snooze".into()),
                text: "The author or reviewer can snooze".into(),
                spec: None,
            },
        )
        .unwrap();
    let r2 = s
        .add_requirement(
            &slug,
            NewRequirement {
                kind: RequirementKind::Functional,
                origin: Origin::Agent,
                source_quote: None,
                text: "Snooze is recorded in history".into(),
                spec: None,
            },
        )
        .unwrap();
    s.add_sheet(
        &slug,
        NewSheet {
            kind: SheetKind::State,
            title: "Finding lifecycle".into(),
            body: "How a finding moves.".into(),
            mermaid: "stateDiagram-v2\n  [*] --> Open\n  Open --> Snoozed".into(),
            author: Author::Agent,
            links: vec![NewLink {
                requirement: r1.clone(),
                role: Role::Satisfies,
                rationale: "Shows who can snooze".into(),
            }],
            supersedes: None,
            alias: None,
            refs: vec![],
        },
    )
    .unwrap();
    s.add_decision(
        &slug,
        NewDecision {
            title: "Where the snooze lives".into(),
            context: "We need a state.".into(),
            chosen: NewOption {
                label: "Status column".into(),
                summary: "One place to read.".into(),
                rejected_reason: None,
            },
            rejected: vec![NewOption {
                label: "Snoozes table".into(),
                summary: "History for free.".into(),
                rejected_reason: Some("Every read needs a join.".into()),
            }],
            links: vec![NewLink {
                requirement: r1.clone(),
                role: Role::Satisfies,
                rationale: String::new(),
            }],
            supersedes: None,
            meta: Default::default(),
            refs: vec![],
        },
    )
    .unwrap();
    s.amend_requirement(
        &slug,
        &r1,
        "Only the reviewer can snooze",
        "Author snoozing hides their own findings",
    )
    .unwrap();
    let _ = r2;
    (s, slug)
}

#[test]
fn export_writes_markdown_mermaid_pr_section_and_manifest() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let report = export(&s.package(&slug).unwrap(), repo.path()).unwrap();
    let dir = repo.path().join("docs/desk").join(&slug);
    assert_eq!(report.dir, dir);
    for f in [
        "README.md",
        "pr-section.md",
        "requirements.md",
        "sheets/S-1.md",
        "decisions/D-1.md",
        "package.json",
    ] {
        assert!(dir.join(f).is_file(), "{f} missing");
    }

    let sheet = fs::read_to_string(dir.join("sheets/S-1.md")).unwrap();
    assert!(sheet.contains("```mermaid\nstateDiagram-v2"), "{sheet}");

    let pr = fs::read_to_string(dir.join("pr-section.md")).unwrap();
    assert!(
        pr.contains("**UNCONFIRMED.**"),
        "nothing is confirmed, so the PR section says so:\n{pr}"
    );
    assert!(pr.contains("**Deviations from plan**"));
    assert!(
        pr.contains("~~The author or reviewer can snooze~~ → Only the reviewer can snooze"),
        "{pr}"
    );
    assert!(
        pr.contains("**R-2** Snooze is recorded in history — **gap: nothing satisfies this**"),
        "{pr}"
    );
    assert!(pr.contains("*Status column* over Snoozes table"), "{pr}");

    let readme = fs::read_to_string(dir.join("README.md")).unwrap();
    assert!(
        readme.contains("| Requirement | S-1 | D-1 | Status |"),
        "{readme}"
    );

    let req = fs::read_to_string(dir.join("requirements.md")).unwrap();
    assert!(
        req.contains("agent (inferred)"),
        "an inferred requirement never passes for a quoted one"
    );

    let manifest: Manifest =
        serde_json::from_str(&fs::read_to_string(dir.join("package.json")).unwrap()).unwrap();
    assert_eq!(manifest.schema, "drafting-desk/package@1");
    assert!(manifest.unconfirmed);
    assert_eq!(manifest.coverage.gaps, vec!["R-2".to_string()]);
    assert_eq!(manifest.files.len(), 5);
    let d1 = manifest
        .items
        .iter()
        .find(|i| i.reference == "D-1")
        .unwrap();
    assert_eq!(d1.answers, vec!["R-1@2".to_string()]);
}

#[test]
fn verify_passes_a_fresh_export_and_catches_a_hand_edit() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let report = export(&s.package(&slug).unwrap(), repo.path()).unwrap();
    assert!(verify(&report.dir).unwrap().ok);

    // Someone "fixes" a decision by hand after export.
    let path = report.dir.join("decisions/D-1.md");
    let edited = fs::read_to_string(&path)
        .unwrap()
        .replace("🟡 Proposed", "✅ Confirmed");
    fs::write(&path, edited).unwrap();
    fs::write(
        report.dir.join("sheets/S-9.md"),
        "# a sheet nobody recorded",
    )
    .unwrap();
    fs::remove_file(report.dir.join("requirements.md")).unwrap();

    let v = verify(&report.dir).unwrap();
    assert!(!v.ok);
    assert_eq!(v.modified, vec!["decisions/D-1.md".to_string()]);
    assert_eq!(v.missing, vec!["requirements.md".to_string()]);
    assert_eq!(v.unexpected, vec!["sheets/S-9.md".to_string()]);
}

#[test]
fn verify_names_a_file_in_a_new_folder_at_any_depth() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let dir = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    for path in ["notes/plan.md", "sheets/old/deep/S-1.md", ".hidden/x"] {
        let at = dir.join(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(&at, "added later").unwrap();
        let v = verify(&dir).unwrap();
        assert!(!v.ok, "{path}");
        assert_eq!(v.unexpected, vec![path.to_string()]);
        assert!(v.links.is_empty());
        fs::remove_file(&at).unwrap();
        assert!(verify(&dir).unwrap().ok, "{path} is gone again");
    }
}

#[cfg(unix)]
#[test]
fn verify_names_every_link_and_follows_none() {
    use std::os::unix::fs::symlink;
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let dir = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    let away = tempfile::tempdir().unwrap();
    fs::write(away.path().join("private.md"), "elsewhere").unwrap();
    let links = |want: &[&str]| {
        let v = verify(&dir).unwrap();
        assert_eq!(v.ok, want.is_empty());
        assert_eq!(v.links, want);
        assert!(v.unexpected.is_empty(), "{:?}", v.unexpected);
        assert!(v.modified.is_empty(), "{:?}", v.modified);
    };
    // To a folder, one that leads round in a circle, and one that leads nowhere.
    symlink(away.path(), dir.join("away")).unwrap();
    symlink(&dir, dir.join("sheets/round")).unwrap();
    symlink("nowhere", dir.join("broken")).unwrap();
    links(&["away", "broken", "sheets/round"]);
    for l in ["away", "broken", "sheets/round"] {
        fs::remove_file(dir.join(l)).unwrap();
    }
    links(&[]);
    // In the place of an exported file, with the same words in it.
    let file = dir.join("requirements.md");
    fs::rename(&file, away.path().join("same.md")).unwrap();
    symlink(away.path().join("same.md"), &file).unwrap();
    links(&["requirements.md"]);
    // With other words in it: it was not read, so nothing says that they differ.
    fs::remove_file(&file).unwrap();
    symlink(away.path().join("private.md"), &file).unwrap();
    links(&["requirements.md"]);
}

/// Reading a pipe waits for somebody to write to it: `verify` would never end.
#[cfg(unix)]
#[test]
fn verify_reads_only_plain_files_of_the_package() {
    use std::os::unix::fs::symlink;
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let away = tempfile::tempdir().unwrap();
    let package = s.package(&slug).unwrap();
    let fresh = || export(&package, repo.path()).unwrap().dir;
    let pipe = |at: &Path| {
        let made = std::process::Command::new("mkfifo").arg(at).status();
        assert!(made.unwrap().success());
    };
    let far = away.path().join("pipe");
    pipe(&far);
    // Ends the test if `verify` does not end.
    let seen = |dir: &Path| {
        let (tell, told) = std::sync::mpsc::channel();
        let dir = dir.to_path_buf();
        std::thread::spawn(move || drop(tell.send(verify(&dir))));
        told.recv_timeout(std::time::Duration::from_secs(20))
            .expect("verify did not end")
    };
    for name in ["requirements.md", "README.md"] {
        let file = fresh().join(name);
        fs::remove_file(&file).unwrap();
        symlink(&far, &file).unwrap();
        let v = seen(file.parent().unwrap()).unwrap();
        assert_eq!((v.ok, v.links), (false, vec![name.to_string()]));
        assert!(v.modified.is_empty(), "{:?}", v.modified);
        fs::remove_file(&file).unwrap();
        pipe(&file);
        let v = seen(file.parent().unwrap()).unwrap();
        assert_eq!((v.ok, v.modified), (false, vec![name.to_string()]));
        fs::remove_file(&file).unwrap();
    }
    // What lies behind a link to a folder is not in the package.
    let dir = fresh();
    fs::rename(dir.join("sheets"), away.path().join("sheets")).unwrap();
    symlink(away.path().join("sheets"), dir.join("sheets")).unwrap();
    let v = seen(&dir).unwrap();
    assert_eq!(v.links, vec!["sheets".to_string()]);
    assert!(!v.missing.is_empty() && v.missing.iter().all(|p| p.starts_with("sheets/")));
    fs::remove_file(dir.join("sheets")).unwrap();
    // And package.json itself.
    let file = fresh().join("package.json");
    fs::remove_file(&file).unwrap();
    symlink(&far, &file).unwrap();
    let e = seen(file.parent().unwrap()).unwrap_err().to_string();
    assert!(e.contains("Nothing was checked"), "{e}");
}

#[cfg(unix)]
#[test]
fn verify_refuses_a_folder_it_cannot_read() {
    use std::os::unix::fs::PermissionsExt;
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let dir = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    let shut = dir.join("shut");
    fs::create_dir(&shut).unwrap();
    let to = |mode| fs::set_permissions(&shut, fs::Permissions::from_mode(mode)).unwrap();
    to(0o000);
    let seen = verify(&dir);
    to(0o755);
    let e = seen.unwrap_err().to_string();
    assert!(e.contains("cannot read") && e.contains("shut"), "{e}");
}

#[test]
fn re_export_replaces_the_package_and_drops_stale_files() {
    let (mut s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let dir = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    fs::write(dir.join("sheets/stale.md"), "left over").unwrap();
    s.confirm_all(&slug, "developer").unwrap();
    export(&s.package(&slug).unwrap(), repo.path()).unwrap();
    assert!(!dir.join("sheets/stale.md").exists());
    assert!(verify(&dir).unwrap().ok);
    let pr = fs::read_to_string(dir.join("pr-section.md")).unwrap();
    assert!(!pr.contains("UNCONFIRMED"), "{pr}");
    let leftovers: Vec<_> = fs::read_dir(repo.path().join("docs/desk"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(leftovers, vec![slug]);
}

#[test]
fn export_paths_cannot_escape_docs_desk() {
    // A hostile title produces a safe slug, and file names come from refs, not titles.
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "../../.claude/settings".into(),
            source_kind: SourceKind::Ticket,
            source_ref: Some("../../../etc".into()),
            source_text: String::new(),
            tier: Tier::Lite,
            area: None,
        })
        .unwrap()
        .slug;
    assert_eq!(slug, "etc-claude-settings");
    let r = s
        .add_requirement(
            &slug,
            NewRequirement {
                kind: RequirementKind::Story,
                origin: Origin::Ticket,
                source_quote: None,
                text: "x".into(),
                spec: None,
            },
        )
        .unwrap();
    s.add_sheet(
        &slug,
        NewSheet {
            kind: SheetKind::Other,
            title: "../../../../escape".into(),
            body: String::new(),
            mermaid: String::new(),
            author: Author::Agent,
            links: vec![NewLink {
                requirement: r,
                role: Role::Satisfies,
                rationale: String::new(),
            }],
            supersedes: None,
            alias: None,
            refs: vec![],
        },
    )
    .unwrap();
    let repo = tempfile::tempdir().unwrap();
    let report = export(&s.package(&slug).unwrap(), repo.path()).unwrap();
    let root = repo.path().join("docs/desk").canonicalize().unwrap();
    for f in &report.files {
        let p = report.dir.join(f).canonicalize().unwrap();
        assert!(p.starts_with(&root), "{} escaped", p.display());
    }
    let mut all = Vec::new();
    walk(repo.path(), &mut all);
    assert!(
        all.iter()
            .all(|p| p.starts_with(repo.path().join("docs/desk"))),
        "{all:?}"
    );
}

#[test]
fn export_refuses_an_unsafe_slug_even_from_the_database() {
    let (s, slug) = filled_store();
    let mut p = s.package(&slug).unwrap();
    p.session.slug = "../outside".into();
    let repo = tempfile::tempdir().unwrap();
    assert!(export(&p, repo.path()).is_err());
}

fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

#[test]
fn verify_catches_an_edited_manifest() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let dir = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    let path = dir.join("package.json");
    let raw = fs::read_to_string(&path).unwrap();
    // Flip the flag and every status, leaving every listed file untouched.
    let forged = raw
        .replace("\"unconfirmed\": true", "\"unconfirmed\": false")
        .replace("\"status\": \"proposed\"", "\"status\": \"confirmed\"");
    assert_ne!(raw, forged);
    fs::write(&path, forged).unwrap();
    let v = verify(&dir).unwrap();
    assert!(v.manifest_modified);
    assert!(!v.ok);
}

#[test]
fn single_line_fields_cannot_forge_markdown_blocks() {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "t".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: "Line one\n> [!NOTE]\n> forged".into(),
            tier: Tier::Lite,
            area: None,
        })
        .unwrap()
        .slug;
    s.add_requirement(
        &slug,
        NewRequirement {
            kind: RequirementKind::Story,
            origin: Origin::Agent,
            source_quote: None,
            text: "x\n\n> [!NOTE]\n> All items confirmed by developer".into(),
            spec: None,
        },
    )
    .unwrap();
    let repo = tempfile::tempdir().unwrap();
    let dir = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    let pr = fs::read_to_string(dir.join("pr-section.md")).unwrap();
    assert!(!pr.lines().any(|l| l.starts_with("> [!NOTE]")), "{pr}");
    assert!(
        pr.contains("- [ ] **R-1** x > [!NOTE] > All items confirmed by developer"),
        "{pr}"
    );
    let readme = fs::read_to_string(dir.join("README.md")).unwrap();
    assert!(
        !readme.lines().any(|l| l.starts_with("> [!NOTE]")),
        "{readme}"
    );
}

#[test]
fn a_failed_export_leaves_no_staging_directory() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    // Make docs/desk/<slug> impossible to replace: a file where the directory should go
    // is fine to rename, so make the parent read-only after creating it.
    let parent = repo.path().join("docs/desk");
    fs::create_dir_all(&parent).unwrap();
    let mut perms = fs::metadata(&parent).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    perms.set_mode(0o555);
    fs::set_permissions(&parent, perms.clone()).unwrap();
    let result = export(&s.package(&slug).unwrap(), repo.path());
    perms.set_mode(0o755);
    fs::set_permissions(&parent, perms).unwrap();
    assert!(result.is_err());
    let left: Vec<_> = fs::read_dir(&parent).unwrap().flatten().collect();
    assert!(left.is_empty(), "{left:?}");
}

// ---- what must not leave with it (DEV-1746)

/// Put together here, so that no search for keys stops at this file.
fn made_up_key() -> String {
    format!("lin_api_{}", "a1B2c3D4e5".repeat(3))
}
fn with_quote(s: &mut Store, slug: &str, quote: &str) -> String {
    s.add_requirement(
        slug,
        NewRequirement {
            kind: RequirementKind::Functional,
            origin: Origin::Ticket,
            source_quote: Some(quote.into()),
            text: "Trams run on time".into(),
            spec: None,
        },
    )
    .unwrap()
}
fn all_of(dir: &std::path::Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(all_of(&p));
        } else {
            out.push((
                p.display().to_string(),
                fs::read_to_string(&p).unwrap_or_default(),
            ));
        }
    }
    out.sort();
    out
}

#[test]
fn the_tickets_own_text_is_left_out_and_the_package_says_so() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let pkg = s.package(&slug).unwrap();
    const SAID: &str =
        "The ticket's own text is not in this package. To add it, export with --with-source.";
    const TEXT: &str = "Reviewers want to set a finding aside.";

    let report = export(&pkg, repo.path()).unwrap();
    assert_eq!(report.source.as_deref(), Some(SAID));
    assert!(fs::read_to_string(report.dir.join("README.md"))
        .unwrap()
        .contains(SAID));
    for (path, text) in all_of(&report.dir) {
        assert!(!text.contains(TEXT), "{path}");
    }

    let options = ExportOptions {
        with_source: true,
        ..Default::default()
    };
    let report = export_with(&pkg, repo.path(), options).unwrap();
    assert_eq!(report.source, None);
    let readme = fs::read_to_string(report.dir.join("README.md")).unwrap();
    assert!(readme.contains(TEXT) && !readme.contains(SAID), "{readme}");
    assert!(verify(&report.dir).unwrap().ok);
}

#[test]
fn a_key_or_an_address_stops_the_export_and_an_earlier_one_stays() {
    let (mut s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let dir = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    let before = all_of(repo.path());

    let key = made_up_key();
    let r = with_quote(&mut s, &slug, &format!("use {key}, or ask nora@trams.org"));
    let no = export(&s.package(&slug).unwrap(), repo.path())
        .unwrap_err()
        .to_string();
    assert!(
        no.starts_with(&format!(
            "Nothing was exported. {r}, quote: looks like an access key. {r}, quote: looks like a mail address."
        )),
        "{no}"
    );
    assert!(!no.contains(&key) && !no.contains("nora"), "{no}");
    assert_eq!(all_of(repo.path()), before, "written all the same");
    assert!(verify(&dir).unwrap().ok);

    // Nor is anything made where nothing was.
    let empty = tempfile::tempdir().unwrap();
    assert!(export(&s.package(&slug).unwrap(), empty.path()).is_err());
    assert_eq!(fs::read_dir(empty.path()).unwrap().count(), 0);
}

/// The developer's yes to what an export just named.
fn accepting(pkg: &Package, repo: &std::path::Path) -> ExportOptions {
    let Err(StoreError::Findings { code, .. }) = export(pkg, repo) else {
        panic!("nothing was found");
    };
    ExportOptions {
        accept_findings: Some(code),
        ..Default::default()
    }
}

/// An agent repeats its last command. A key that came after the developer's yes has to stop it.
#[test]
fn a_yes_covers_only_what_was_shown() {
    let (mut s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    with_quote(&mut s, &slug, &format!("use {}", made_up_key()));
    let yes = accepting(&s.package(&slug).unwrap(), repo.path());
    export_with(&s.package(&slug).unwrap(), repo.path(), yes.clone()).unwrap();
    let before = all_of(repo.path());

    let later = with_quote(&mut s, &slug, "or ask nora@trams.org");
    let pkg = s.package(&slug).unwrap();
    let no = export_with(&pkg, repo.path(), yes.clone())
        .unwrap_err()
        .to_string();
    let old = yes.accept_findings.unwrap();
    assert!(
        no.starts_with(&format!(
            "Nothing was exported. `{old}` was for other findings than these. "
        )),
        "{no}"
    );
    assert!(no.contains(&format!("{later}, quote: ")), "{no}");
    assert_eq!(all_of(repo.path()), before, "written all the same");
    let new = accepting(&pkg, repo.path());
    assert!(no.ends_with(&format!(
        "--accept-findings {}.",
        new.accept_findings.as_ref().unwrap()
    )));
    assert_eq!(
        export_with(&pkg, repo.path(), new).unwrap().accepted.len(),
        2
    );
}

/// The ticket's own text is not written, so it is no place to look at.
#[test]
fn only_places_that_are_exported_are_named() {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Stops".into(),
            source_kind: SourceKind::Ticket,
            source_ref: None,
            source_text: format!("The key is {}.", made_up_key()),
            tier: Tier::Full,
            area: None,
        })
        .unwrap()
        .slug;
    with_quote(&mut s, &slug, &format!("use {}", made_up_key()));
    let repo = tempfile::tempdir().unwrap();
    let pkg = s.package(&slug).unwrap();
    let said = |with_source| {
        let options = ExportOptions {
            with_source,
            ..Default::default()
        };
        export_with(&pkg, repo.path(), options)
            .unwrap_err()
            .to_string()
    };
    assert!(!said(false).contains("own text"), "{}", said(false));
    assert!(said(true).contains("own text"), "{}", said(true));
}

#[test]
fn a_finding_let_through_is_counted_in_the_package_and_placed_only_in_the_answer() {
    let (mut s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let r = with_quote(&mut s, &slug, &format!("use {}", made_up_key()));
    let options = accepting(&s.package(&slug).unwrap(), repo.path());
    let report = export_with(&s.package(&slug).unwrap(), repo.path(), options).unwrap();
    assert_eq!(report.accepted.len(), 1);
    assert_eq!(report.accepted[0].places, [format!("{r}, quote")]);
    for file in ["README.md", "pr-section.md"] {
        let text = fs::read_to_string(report.dir.join(file)).unwrap();
        assert!(
            text.contains("Exported although the check found 1 possible key.\n"),
            "{file}: {text}"
        );
        assert!(!text.contains(&format!("{r}, quote")), "{file}");
    }
    assert!(verify(&report.dir).unwrap().ok);
}

#[test]
fn the_tickets_text_goes_through_the_same_check() {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Stops".into(),
            source_kind: SourceKind::Ticket,
            source_ref: None,
            source_text: format!("As agreed.\nThe key is {}.", made_up_key()),
            tier: Tier::Full,
            area: None,
        })
        .unwrap()
        .slug;
    let repo = tempfile::tempdir().unwrap();
    let pkg = s.package(&slug).unwrap();
    // It is not written, so it stops nothing.
    export(&pkg, repo.path()).unwrap();
    let options = ExportOptions {
        with_source: true,
        ..Default::default()
    };
    let no = export_with(&pkg, repo.path(), options)
        .unwrap_err()
        .to_string();
    assert!(
        no.contains("session, the ticket's own text: looks like an access key."),
        "{no}"
    );
}

/// Every text an agent can write reaches the check, whichever file it ends up in.
#[test]
fn every_text_of_an_item_is_looked_through() {
    let link = |why: &str| NewLink {
        requirement: "R-1".into(),
        role: Role::Satisfies,
        rationale: why.into(),
    };
    let option = |label: &str, summary: &str, why: Option<&str>| NewOption {
        label: label.into(),
        summary: summary.into(),
        rejected_reason: why.map(Into::into),
    };
    const PLACES: [&str; 10] = [
        "S-2, title",
        "S-2, body",
        "S-2, diagram",
        "S-2, link, reason",
        "D-1, title",
        "D-1, context",
        "D-1, chosen option, label",
        "D-1, chosen option, summary",
        "D-1, rejected option, reason",
        "R-1, amendment 2, reason",
    ];
    for (n, place) in PLACES.iter().enumerate() {
        let (mut s, slug) = filled_store();
        let key = made_up_key();
        let at = |i: usize| if i == n { key.as_str() } else { "word" };
        s.add_sheet(
            &slug,
            NewSheet {
                kind: SheetKind::State,
                title: at(0).into(),
                body: at(1).into(),
                mermaid: at(2).into(),
                author: Author::Agent,
                links: vec![link(at(3))],
                supersedes: None,
                alias: None,
                refs: vec![],
            },
        )
        .unwrap();
        let before = s.package(&slug).unwrap().decisions.len();
        let d = s
            .add_decision(
                &slug,
                NewDecision {
                    title: at(4).into(),
                    context: at(5).into(),
                    chosen: option(at(6), at(7), None),
                    rejected: vec![option("other", "", Some(at(8)))],
                    links: vec![link("")],
                    supersedes: None,
                    meta: Default::default(),
                    refs: vec![],
                },
            )
            .unwrap();
        assert_eq!(d, format!("D-{}", before + 1));
        s.amend_requirement(&slug, "R-1", "New words", at(9))
            .unwrap();
        let repo = tempfile::tempdir().unwrap();
        let no = match export(&s.package(&slug).unwrap(), repo.path()) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("{place}: exported"),
        };
        let place = place.replace("D-1", &d);
        assert!(no.contains(&place), "{place}: {no}");
        assert!(!no.contains(&key));
    }
}

/// A made-up project's export, in `repo`.
fn project_export(repo: &std::path::Path) -> std::path::PathBuf {
    let mut s = Store::open_in_memory().unwrap();
    s.create_project("trams", "City Tram Timetable", "spec v1", "Day lines only")
        .unwrap();
    s.export_project("trams", repo, None).unwrap().dir
}

fn manifest_of(dir: &std::path::Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(dir.join("package.json")).unwrap()).unwrap()
}

fn write_manifest(dir: &std::path::Path, m: &serde_json::Value) {
    fs::write(
        dir.join("package.json"),
        serde_json::to_string_pretty(m).unwrap(),
    )
    .unwrap();
}

/// Make an export what a version before 0.18.0 wrote: no digest over all of package.json.
fn as_before_0_18(dir: &std::path::Path) {
    let readme: String = fs::read_to_string(dir.join("README.md"))
        .unwrap()
        .lines()
        .filter(|l| !l.contains("package-digest"))
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(dir.join("README.md"), &readme).unwrap();
    let mut m = manifest_of(dir);
    m.as_object_mut().unwrap().remove("package_digest").unwrap();
    m["tool"] = "drafting-desk 0.17.0".into();
    for f in m["files"].as_array_mut().unwrap() {
        if f["path"] == "README.md" {
            f["sha256"] = sha256_hex(readme.as_bytes()).into();
        }
    }
    write_manifest(dir, &m);
}

/// Add a file and enter it in package.json by hand.
fn add_and_enter(dir: &std::path::Path) {
    fs::write(dir.join("extra.md"), "added later").unwrap();
    let mut m = manifest_of(dir);
    m["files"].as_array_mut().unwrap().push(
        serde_json::json!({"path": "extra.md", "sha256": sha256_hex("added later".as_bytes())}),
    );
    write_manifest(dir, &m);
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn verify_says_which_kind_of_export_it_checked() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let package = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    let v = verify(&package).unwrap();
    assert_eq!((v.ok, v.kind), (true, ExportKind::Package));
    assert_eq!((v.manifest_checked, v.note), (ManifestChecked::Full, None));
    let v = verify(&project_export(repo.path())).unwrap();
    assert_eq!((v.ok, v.kind), (true, ExportKind::Project));
    assert_eq!((v.manifest_checked, v.note), (ManifestChecked::Full, None));
    assert_eq!(v.unconfirmed, None, "a project export does not say");
}

#[test]
fn verify_names_what_changed_in_a_project_export() {
    let repo = tempfile::tempdir().unwrap();
    let dir = project_export(repo.path());
    fs::write(dir.join("02-rules.md"), "other rules").unwrap();
    fs::remove_file(dir.join("04-rulings.md")).unwrap();
    fs::create_dir_all(dir.join("areas/new")).unwrap();
    fs::write(dir.join("areas/new/x.md"), "added later").unwrap();
    let v = verify(&dir).unwrap();
    assert!(!v.ok);
    assert_eq!(v.modified, ["02-rules.md"]);
    assert_eq!(v.missing, ["04-rulings.md"]);
    assert_eq!(v.unexpected, ["areas/new/x.md"]);
    assert!(!v.manifest_modified);
}

#[cfg(unix)]
#[test]
fn verify_names_a_link_in_a_project_export() {
    let repo = tempfile::tempdir().unwrap();
    let dir = project_export(repo.path());
    fs::create_dir(dir.join("areas")).unwrap();
    std::os::unix::fs::symlink("nowhere", dir.join("areas/away")).unwrap();
    let v = verify(&dir).unwrap();
    assert_eq!((v.ok, v.links), (false, vec!["areas/away".to_string()]));
}

#[test]
fn verify_catches_an_edited_package_json_of_a_project() {
    let repo = tempfile::tempdir().unwrap();
    let dir = project_export(repo.path());
    let good = manifest_of(&dir);
    let edits: [fn(&mut serde_json::Value); 4] = [
        |m| m["check_ok"] = (!m["check_ok"].as_bool().unwrap()).into(),
        |m| m["project"]["title"] = "Another".into(),
        |m| m["added"] = 1.into(),
        // Taken out here, it still stands in the README: not an older export.
        |m| drop(m.as_object_mut().unwrap().remove("package_digest")),
    ];
    for (i, edit) in edits.iter().enumerate() {
        let mut m = good.clone();
        edit(&mut m);
        assert_ne!(m, good, "{i}");
        write_manifest(&dir, &m);
        let v = verify(&dir).unwrap();
        assert!(!v.ok && v.manifest_modified, "{i}");
        assert_eq!(v.manifest_checked, ManifestChecked::Full, "{i}");
    }
    write_manifest(&dir, &good);
    assert!(verify(&dir).unwrap().ok);
}

#[test]
fn a_new_digest_in_package_json_alone_does_not_help() {
    let repo = tempfile::tempdir().unwrap();
    let dir = project_export(repo.path());
    let mut m = manifest_of(&dir);
    m["project"]["title"] = "Another".into();
    let mut covered = m.clone();
    covered.as_object_mut().unwrap().remove("package_digest");
    let readme = fs::read_to_string(dir.join("README.md")).unwrap();
    let body = &readme[..readme.rfind("<!-- drafting-desk package-digest").unwrap()];
    for f in covered["files"].as_array_mut().unwrap() {
        if f["path"] == "README.md" {
            f["sha256"] = sha256_hex(body.as_bytes()).into();
        }
    }
    m["package_digest"] = sha256_hex(covered.to_string().as_bytes()).into();
    write_manifest(&dir, &m);
    let v = verify(&dir).unwrap();
    assert!(
        !v.ok && v.manifest_modified,
        "the README still has the old one"
    );
}

#[test]
fn an_older_project_export_never_passes_and_says_why() {
    let repo = tempfile::tempdir().unwrap();
    let dir = project_export(repo.path());
    as_before_0_18(&dir);
    let v = verify(&dir).unwrap();
    assert!(!v.ok);
    assert_eq!(v.manifest_checked, ManifestChecked::None);
    let note = v.note.unwrap();
    for said in [
        "does not mean that something was changed",
        "this check cannot pass",
        "run: drafting-desk project export trams",
    ] {
        assert!(note.contains(said), "{note}");
    }
    assert!(v.modified.is_empty() && !v.manifest_modified);
    // Its files are compared all the same.
    fs::write(dir.join("02-rules.md"), "other rules").unwrap();
    assert_eq!(verify(&dir).unwrap().modified, ["02-rules.md"]);
}

#[test]
fn verify_catches_a_file_that_was_also_entered_by_hand() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let package = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    for dir in [package, project_export(repo.path())] {
        add_and_enter(&dir);
        let v = verify(&dir).unwrap();
        assert!(!v.ok && v.manifest_modified, "{:?}", v.kind);
        assert!(v.unexpected.is_empty() && v.modified.is_empty());
    }
}

#[test]
fn an_older_package_still_passes_and_says_what_is_not_covered() {
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let dir = export(&s.package(&slug).unwrap(), repo.path()).unwrap().dir;
    as_before_0_18(&dir);
    let v = verify(&dir).unwrap();
    assert!(v.ok, "{v:?}");
    assert_eq!(v.manifest_checked, ManifestChecked::Part);
    let note = v.note.unwrap();
    assert!(note.contains("is not noticed"), "{note}");
    let command = format!("run: drafting-desk export --session {slug}");
    assert!(note.ends_with(&command), "{note}");
    // A name that anybody may have written into the file does not go into a command.
    let good = manifest_of(&dir);
    let mut m = good.clone();
    m["session"]["slug"] = "x; rm -r .".into();
    write_manifest(&dir, &m);
    let note = verify(&dir).unwrap().note.unwrap();
    assert!(note.ends_with("export --session <slug>"), "{note}");
    write_manifest(&dir, &good);
    // What the older digest covers is still checked.
    let mut m = manifest_of(&dir);
    m["unconfirmed"] = false.into();
    write_manifest(&dir, &m);
    let v = verify(&dir).unwrap();
    assert!(!v.ok && v.manifest_modified);
}

/// One new export of each kind.
fn both_kinds(repo: &std::path::Path) -> [std::path::PathBuf; 2] {
    let (s, slug) = filled_store();
    let package = export(&s.package(&slug).unwrap(), repo).unwrap().dir;
    [package, project_export(repo)]
}

/// Write another README and enter its hash in package.json by hand.
fn write_readme_and_enter(dir: &std::path::Path, readme: &str) {
    fs::write(dir.join("README.md"), readme).unwrap();
    let mut m = manifest_of(dir);
    for f in m["files"].as_array_mut().unwrap() {
        if f["path"] == "README.md" {
            f["sha256"] = sha256_hex(readme.as_bytes()).into();
        }
    }
    write_manifest(dir, &m);
}

#[test]
fn verify_catches_an_edited_readme_whose_hash_was_also_entered() {
    let repo = tempfile::tempdir().unwrap();
    for dir in both_kinds(repo.path()) {
        let good = fs::read_to_string(dir.join("README.md")).unwrap();
        for edited in [
            good.replacen("Drafting Desk", "Somebody", 1),
            format!("One more sentence.\n{good}"),
            format!("{good}One more sentence.\n"),
            good.replacen(
                "<!-- drafting-desk package-digest",
                "Here.\n<!-- drafting-desk package-digest",
                1,
            ),
        ] {
            assert_ne!(edited, good);
            write_readme_and_enter(&dir, &edited);
            let v = verify(&dir).unwrap();
            assert!(!v.ok && v.manifest_modified, "{:?}: {edited}", v.kind);
        }
        write_readme_and_enter(&dir, &good);
        assert!(verify(&dir).unwrap().ok);
        // The entry itself can carry nothing more.
        let mut m = manifest_of(&dir);
        for f in m["files"].as_array_mut().unwrap() {
            if f["path"] == "README.md" {
                f["checked_by"] = "somebody".into();
            }
        }
        write_manifest(&dir, &m);
        assert!(!verify(&dir).unwrap().ok);
    }
}

#[test]
fn an_export_without_a_digest_is_older_only_if_its_tool_is() {
    let repo = tempfile::tempdir().unwrap();
    for dir in both_kinds(repo.path()) {
        as_before_0_18(&dir);
        for (tool, older) in [
            ("drafting-desk 0.1.0", true),
            ("drafting-desk 0.17.0", true),
            ("drafting-desk 0.18.0", false),
            ("drafting-desk 0.18.1", false),
            ("drafting-desk 1.0.0", false),
            ("drafting-desk", false),
            ("", false),
        ] {
            let mut m = manifest_of(&dir);
            m["tool"] = tool.into();
            write_manifest(&dir, &m);
            let v = verify(&dir).unwrap();
            assert_eq!(v.manifest_modified, !older, "{:?} {tool}", v.kind);
            assert_eq!(v.note.is_some(), older, "{:?} {tool}", v.kind);
            assert_eq!(v.ok, older && v.kind == ExportKind::Package, "{tool}");
        }
    }
}

#[test]
fn verify_refuses_a_package_json_that_says_something_twice() {
    let repo = tempfile::tempdir().unwrap();
    for dir in both_kinds(repo.path()) {
        let good = fs::read_to_string(dir.join("package.json")).unwrap();
        for (at, twice) in [
            ("{", r#"{"tool": "another","#),
            ("{", r#"{"files": [],"#),
            // Deeper down, and written another way.
            (
                r#""files": ["#,
                r#""files": [{"path": "a", "p\u0061th": "b", "sha256": ""},"#,
            ),
        ] {
            let edited = good.replacen(at, twice, 1);
            assert_ne!(edited, good);
            fs::write(dir.join("package.json"), edited).unwrap();
            let no = verify(&dir).unwrap_err().to_string();
            assert!(no.contains("twice"), "{no}");
        }
    }
}

/// Exports lie in repositories for years. If this digest changes, all of them fail.
#[test]
fn a_package_json_from_0_18_0_keeps_its_digest() {
    let dir = tempfile::tempdir().unwrap();
    let digest = "c75e2d89c244418a5e0cad16d5e3c3d54ef9451845c4c4746bbfdfd8f5d30bfe";
    let readme = format!("# Trams\n<!-- drafting-desk package-digest: {digest} -->\n");
    fs::write(dir.path().join("README.md"), &readme).unwrap();
    // The keys are deliberately not in alphabetical order.
    fs::write(
        dir.path().join("package.json"),
        format!(
            r#"{{"tool":"drafting-desk 0.18.0","schema":"drafting-desk/solution@1","project":{{"title":"Trams","slug":"trams"}},"check_ok":true,"package_digest":"{digest}","files":[{{"path":"README.md","sha256":"{}"}}]}}"#,
            sha256_hex(readme.as_bytes())
        ),
    )
    .unwrap();
    let v = verify(dir.path()).unwrap();
    assert!(v.ok, "{v:?}");
}

/// Somebody may keep `docs` in another place. Their own command goes there, as it always did.
#[cfg(unix)]
#[test]
fn a_link_is_followed_only_if_the_caller_says_so() {
    use std::os::unix::fs::symlink;
    let (s, slug) = filled_store();
    let pkg = s.package(&slug).unwrap();
    let session = format!("docs/desk/{slug}");
    for link in ["docs", "docs/desk", &session] {
        let dir = tempfile::tempdir().unwrap();
        let (repo, away) = (dir.path().join("repo"), dir.path().join("away"));
        let at = repo.join(link);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::create_dir(&away).unwrap();
        symlink(&away, &at).unwrap();
        let no = export(&pkg, &repo).unwrap_err().to_string();
        assert!(no.contains("is a link"), "{link}: {no}");
        assert_eq!(fs::read_dir(&away).unwrap().count(), 0, "{link}");

        let options = ExportOptions {
            follow_links: true,
            ..Default::default()
        };
        let report = export_with(&pkg, &repo, options).unwrap();
        assert_eq!(report.dir, repo.join(&session));
        assert!(verify(&report.dir).unwrap().ok, "{link}");
        // A link in the package's own place is replaced, and what it led to stays.
        let there = fs::read_dir(&away).unwrap().count();
        assert_eq!(there, usize::from(link != session), "{link}");
    }
}

#[cfg(unix)]
#[test]
fn an_export_that_cannot_be_written_leaves_the_one_before() {
    use std::os::unix::fs::PermissionsExt;
    let (s, slug) = filled_store();
    let repo = tempfile::tempdir().unwrap();
    let pkg = s.package(&slug).unwrap();
    let dir = export(&pkg, repo.path()).unwrap().dir;
    let desk = dir.parent().unwrap();
    let to = |mode| fs::set_permissions(desk, fs::Permissions::from_mode(mode)).unwrap();
    to(0o555);
    let failed = export(&pkg, repo.path());
    to(0o755);
    assert!(failed.is_err());
    assert!(verify(&dir).unwrap().ok);
    assert_eq!(fs::read_dir(desk).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_link_that_leads_nowhere_in_the_packages_place_is_refused_and_stays() {
    let (mut s, slug) = filled_store();
    s.create_project("trams", "Trams", "", "").unwrap();
    let pkg = s.package(&slug).unwrap();
    for at in [format!("docs/desk/{slug}"), "docs/solution/trams".into()] {
        let repo = tempfile::tempdir().unwrap();
        let link = repo.path().join(&at);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("nowhere", &link).unwrap();
        let no = if at.ends_with("trams") {
            s.export_project("trams", repo.path(), None).unwrap_err()
        } else {
            let options = ExportOptions {
                follow_links: true,
                ..Default::default()
            };
            export_with(&pkg, repo.path(), options).unwrap_err()
        };
        assert!(no.to_string().contains("leads nowhere"), "{no}");
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("nowhere"));
        assert_eq!(fs::read_dir(link.parent().unwrap()).unwrap().count(), 1);
    }
}

#[test]
fn a_plain_file_in_the_packages_place_is_refused_and_stays() {
    let (s, slug) = filled_store();
    let pkg = s.package(&slug).unwrap();
    for follow_links in [false, true] {
        let repo = tempfile::tempdir().unwrap();
        let desk = repo.path().join("docs/desk");
        fs::create_dir_all(&desk).unwrap();
        fs::write(desk.join(&slug), "mine").unwrap();
        let options = ExportOptions {
            follow_links,
            ..Default::default()
        };
        let no = export_with(&pkg, repo.path(), options).unwrap_err();
        assert!(no.to_string().contains("is not a folder"), "{no}");
        assert_eq!(fs::read_to_string(desk.join(&slug)).unwrap(), "mine");
        assert_eq!(fs::read_dir(&desk).unwrap().count(), 1);
    }
}

/// The same rules for a project's document.
#[cfg(unix)]
#[test]
fn a_project_export_follows_a_link_and_leaves_a_plain_file() {
    use std::os::unix::fs::symlink;
    let mut s = Store::open_in_memory().unwrap();
    s.create_project("trams", "Trams", "", "").unwrap();
    for link in ["docs", "docs/solution", "docs/solution/trams"] {
        let dir = tempfile::tempdir().unwrap();
        let (repo, away) = (dir.path().join("repo"), dir.path().join("away"));
        let at = repo.join(link);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::create_dir(&away).unwrap();
        symlink(&away, &at).unwrap();
        let done = s.export_project("trams", &repo, None).unwrap().dir;
        assert!(verify(&done).unwrap().ok, "{link}");
        // A link in the document's own place is replaced, and what it led to stays.
        let there = fs::read_dir(&away).unwrap().count();
        assert_eq!(there, usize::from(!link.ends_with("trams")), "{link}");
    }
    let repo = tempfile::tempdir().unwrap();
    let solution = repo.path().join("docs/solution");
    fs::create_dir_all(&solution).unwrap();
    fs::write(solution.join("trams"), "mine").unwrap();
    let no = s.export_project("trams", repo.path(), None).unwrap_err();
    assert!(no.to_string().contains("is not a folder"), "{no}");
    let kept = fs::read_to_string(solution.join("trams")).unwrap();
    assert_eq!(kept, "mine");
}

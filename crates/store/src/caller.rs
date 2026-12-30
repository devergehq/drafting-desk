//! Who a command or a page change comes from, when Millryte joins several Macs.
//!
//! The Millryte app says it in one JSON object (`MILLRYTE_CALLER` for a command, the header
//! `Millryte-Caller` for a page). The object is a claim that takes rights away: nothing in it
//! confirms, chooses or answers anything. With `here` = false an export needs no repository, so
//! `here` has to be said, and what is not said is refused. Without it, and without a `mac.json`, nothing in
//! this file does anything, and no row is written that was not written before.
//!
//! **Who wrote a row** is kept beside it, in `written`, and never in it, so that no row from
//! before changes and no name of a Mac gets into an export. Triggers that belong to this
//! connection alone write it down. So no command can forget to, and it is part of the same write.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use crate::error::{Result, StoreError};
use crate::util::{json_said_once, now, Ask as _};
use crate::{session_id, Store};

/// A Mac: its public key, which says which one it is, and its name, which can change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mac {
    pub id: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub mac: Mac,
    /// Made on the Mac with the records itself.
    pub here: bool,
    pub project: Option<String>,
    pub workspace: Option<String>,
    pub session: Option<String>,
    pub sign_off: bool,
    pub call: Option<String>,
    /// Earlier calls whose messages never reached this agent.
    pub lost: Vec<String>,
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

type Said<T> = std::result::Result<T, String>;

fn text(v: &Value, key: &str) -> Said<Option<String>> {
    match &v[key] {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
        _ => Err(format!("`{key}` is not a text")),
    }
}

fn yes(v: &Value, key: &str) -> Said<bool> {
    match &v[key] {
        Value::Null => Ok(false),
        Value::Bool(b) => Ok(*b),
        _ => Err(format!("`{key}` is not true or false")),
    }
}

impl Mac {
    pub fn read(v: &Value, id: &str, name: &str) -> Said<Mac> {
        let key = v[id].as_str().filter(|m| hex(m, 64));
        Ok(Mac {
            id: key
                .ok_or(format!("`{id}` is not the key of a Mac"))?
                .to_string(),
            name: text(v, name)?,
        })
    }

    /// Its name, or the start of its key for one that never said its name.
    pub fn called(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id[..8])
    }
}

impl Caller {
    /// The object as Millryte writes it. What is missing counts as missing; what is there and
    /// is not understood is refused, and never taken for "nothing said".
    pub fn read(raw: &str) -> Said<Caller> {
        let v = json_said_once(raw).map_err(|e| e.to_string())?;
        if !v.is_object() {
            return Err("it is no JSON object".into());
        }
        if v["format"] != 1 {
            return Err(format!("`format` is {}, and this knows 1", v["format"]));
        }
        let number = |v: &Value| v.as_str().filter(|c| hex(c, 32)).map(str::to_string);
        let call = match &v["call"] {
            Value::Null => None,
            c => Some(number(c).ok_or("`call` is not the number of a call")?),
        };
        let lost = match &v["lost"] {
            Value::Null => Some(vec![]),
            Value::Array(all) => all.iter().map(number).collect(),
            _ => None,
        };
        Ok(Caller {
            mac: Mac::read(&v, "mac", "mac_name")?,
            here: match &v["here"] {
                Value::Null => return Err("`here` is missing".into()),
                _ => yes(&v, "here")?,
            },
            project: text(&v, "project")?,
            workspace: text(&v, "workspace")?,
            session: text(&v, "session")?,
            sign_off: yes(&v, "sign_off")?,
            call,
            lost: lost.ok_or("`lost` is not a list of calls")?,
        })
    }

    /// Something done on the Mac with the records, with nothing known but the Mac.
    pub fn on(mac: Mac) -> Caller {
        Caller {
            mac,
            here: true,
            project: None,
            workspace: None,
            session: None,
            sign_off: true,
            call: None,
            lost: vec![],
        }
    }

    /// A command on the Mac with the records that was started without the object: what its folder
    /// and its environment say. An Allele session works in `….allele/sessions/<project>/<id>`.
    pub fn from_folder(mac: Mac, folder: &Path, session: Option<String>) -> Caller {
        let parts: Vec<_> = folder
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let at = parts
            .windows(4)
            .find(|w| w[0] == ".allele" && w[1] == "sessions");
        Caller {
            project: at.map(|w| w[2].clone()),
            workspace: at.map(|w| w[3].clone()),
            session,
            ..Caller::on(mac)
        }
    }

    /// Held against this Mac's own `mac.json`, where it has the records: `here` is true for this
    /// Mac and for no other. A wrong one could be noted for all old rows for good. The name there
    /// is the newest one of this Mac.
    pub fn held_against(mut self, records: Option<&Mac>) -> Said<Caller> {
        let Some(mac) = records else { return Ok(self) };
        if self.here != (self.mac.id == mac.id) {
            return Err(match self.here {
                true => "`here` is true for another Mac than this one".into(),
                false => "`here` is false for this Mac".into(),
            });
        }
        if self.here && mac.name.is_some() {
            self.mac.name.clone_from(&mac.name);
        }
        Ok(self)
    }

    /// Whether the user's decisions may come from this Mac. It never replaces their sign-in.
    pub fn may_sign_off(&self) -> bool {
        self.here || self.sign_off
    }

    /// What makes it the same agent again, beside its Mac.
    fn known_by(&self) -> String {
        match (&self.workspace, &self.session) {
            (Some(w), _) => format!("workspace {w}"),
            (None, Some(s)) => format!("session {s}"),
            (None, None) => String::new(),
        }
    }
}

/// Where Millryte says which role this Mac has.
pub fn mac_file() -> Option<PathBuf> {
    Some(std::env::home_dir()?.join(".millryte").join("mac.json"))
}

/// This Mac, if it has the records, or `None` if it was never joined to another. An error says
/// why no store may be opened here: the records are on another Mac, or that cannot be told.
/// Read each time and never kept.
pub fn this_mac(file: &Path) -> Said<Option<Mac>> {
    let unclear = |why: String| {
        format!("Millryte's mac.json cannot be used ({why}), so there is no telling where the records are. Nothing was done.")
    };
    let raw = match std::fs::read_to_string(file) {
        Ok(raw) => raw,
        // A link that leads nowhere is not the same as no file.
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && std::fs::symlink_metadata(file).is_err() =>
        {
            return Ok(None)
        }
        Err(e) => return Err(unclear(e.to_string())),
    };
    let v = json_said_once(&raw).map_err(|e| unclear(e.to_string()))?;
    if v["format"] != 1 {
        return Err(unclear(format!("its format is {}", v["format"])));
    }
    match v["role"].as_str() {
        Some("records") => Mac::read(&v, "id", "name").map(Some).map_err(unclear),
        Some("joined") => {
            let records = Mac::read(&v["records"], "id", "name").map_err(unclear)?;
            Err(format!(
                "The records are on {}, and this Mac is joined to it. Drafting Desk opens no store here. Nothing was done.",
                records.called()
            ))
        }
        _ => Err(unclear("its role is not known".into())),
    }
}

/// Who wrote something, as it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Writer {
    pub mac: String,
    pub mac_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// The user, on a page.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub page: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Written {
    #[serde(flatten)]
    pub by: Writer,
    /// Who changed it last, if that was another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_by: Option<Writer>,
}

/// The caller this connection works for.
pub(crate) struct Working {
    pub(crate) agent: i64,
    pub(crate) mac: String,
    pub(crate) call: Option<String>,
    pub(crate) lost: Vec<String>,
}

const PAGE: &str = "page";

/// What is noted when it is made, and which of its columns are what it says. A change of any other,
/// such as what replaced it, is no edit.
const NOTED: [(&str, &str); 13] = [
    ("sessions", "pr_url"),
    ("requirements", "text, intent, withdrawn_reason"),
    ("sheets", "body, mermaid, section, withdrawn_reason"),
    ("decisions", "withdrawn_reason"),
    ("points", "withdrawn_reason"),
    ("entries", "text, detail, tag, withdrawn_reason"),
    ("figures", "caption, tag, withdrawn_reason"),
    ("changes", ""),
    ("heard", ""),
    ("withdrawals", ""),
    ("messages", ""),
    ("rulings", ""),
    ("questions", "question, owner, state, answer"),
];
/// These the user makes on a page too. What else a page writes is an agent's work that the user
/// agreed to, and stays the agent's.
const ON_A_PAGE: [&str; 3] = ["messages", "rulings", "questions"];

fn triggers() -> String {
    let mut sql = String::from(
        "PRAGMA temp_store = MEMORY;
         CREATE TEMP TABLE writing (agent INTEGER NOT NULL, sign_off INTEGER, page INTEGER NOT NULL);",
    );
    let note = |table: &str, act: &str, when: &str, does: &str| {
        format!(
            "CREATE TEMP TRIGGER note_{table}_{does} AFTER {act} ON main.{table} WHEN EXISTS (SELECT 1 FROM writing WHERE {when})
             BEGIN INSERT INTO written (kind, item, agent, sign_off, act, at)
               SELECT '{table}', NEW.id, agent, sign_off, '{does}', strftime('%Y-%m-%dT%H:%M:%SZ', 'now') FROM writing; END;"
        )
    };
    for (table, says) in NOTED {
        let when = match ON_A_PAGE.contains(&table) {
            true => "1",
            false => "NOT page",
        };
        sql += &note(table, "INSERT", when, "made");
        if !says.is_empty() {
            sql += &note(table, &format!("UPDATE OF {says}"), when, "changed");
        }
    }
    // The user agreed to an agent's edit: the words are that agent's.
    sql += "CREATE TEMP TRIGGER note_agreed AFTER UPDATE OF answer ON main.changes
        WHEN NEW.answer = 'yes' AND EXISTS (SELECT 1 FROM edits WHERE change_id = NEW.id) AND EXISTS (SELECT 1 FROM writing WHERE page)
        BEGIN INSERT INTO written (kind, item, agent, act, at)
          SELECT NEW.target_kind || 's', NEW.target_id, agent, 'changed', strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
          FROM written WHERE kind = 'changes' AND item = NEW.id AND act = 'made'; END;
        CREATE TEMP TRIGGER note_activity_made AFTER INSERT ON main.presence WHEN NEW.activity IS NOT NULL
        BEGIN INSERT INTO written (kind, item, agent, act, at) SELECT 'presence', NEW.session_id, agent, 'made', NEW.activity_at FROM writing; END;
        CREATE TEMP TRIGGER note_activity AFTER UPDATE OF activity ON main.presence WHEN NEW.activity IS NOT NULL
        BEGIN INSERT INTO written (kind, item, agent, act, at) SELECT 'presence', NEW.session_id, agent, 'made', NEW.activity_at FROM writing; END;";
    sql
}

const WRITER: &str = "a.mac, m.name, a.project, a.workspace, a.session, a.known_by = 'page'";

fn writer(r: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<Writer> {
    let mac = Mac {
        id: r.get(at)?,
        name: r.get(at + 1)?,
    };
    Ok(Writer {
        mac_name: mac.called().to_string(),
        mac: mac.id,
        project: r.get(at + 2)?,
        workspace: r.get(at + 3)?,
        session: r.get(at + 4)?,
        page: r.get(at + 5)?,
    })
}

impl Store {
    /// From now on, note this caller with everything that is written: an agent's command, or
    /// with `page` the user on a page. `None`: note nothing, as before there were several Macs.
    pub fn work_for(&mut self, who: Option<&Caller>, page: bool) -> Result<()> {
        if self.working.take().is_some() {
            self.conn.execute("DELETE FROM temp.writing", [])?;
        }
        let Some(who) = who else { return Ok(()) };
        self.note_mac(&who.mac, who.here)?;
        let agent = self.agent(who, page)?;
        if !self.notes {
            self.conn.execute_batch(&triggers())?;
            self.notes = true;
        }
        self.conn.execute(
            "INSERT INTO temp.writing (agent, sign_off, page) VALUES (?1, ?2, ?3)",
            params![agent, page.then_some(who.may_sign_off()), page],
        )?;
        self.working = Some(Working {
            agent,
            mac: who.mac.id.clone(),
            call: who.call.clone(),
            lost: who.lost.clone(),
        });
        Ok(())
    }

    /// Keep the newest name seen for a Mac. With `here`, it is also the one that rows without a
    /// Mac belong to, unless one was noted before: that is noted once, for good.
    pub fn note_mac(&mut self, mac: &Mac, here: bool) -> Result<()> {
        let known: Option<Option<String>> = self
            .conn
            .ask("SELECT name FROM macs WHERE id = ?1", [&mac.id], |r| {
                r.get(0)
            })
            .optional()?;
        let named = known.is_some_and(|name| mac.name.is_none() || name == mac.name);
        if named && (!here || self.old_rows_mac()?.is_some()) {
            return Ok(());
        }
        self.whole(|s| {
            s.conn.execute(
                "INSERT INTO macs (id, name) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET name = coalesce(excluded.name, name)",
                params![mac.id, mac.name],
            )?;
            if here {
                s.conn.execute(
                    "INSERT INTO old_rows_mac (one, mac, noted_at) VALUES (1, ?1, ?2) ON CONFLICT DO NOTHING",
                    params![mac.id, now()],
                )?;
            }
            Ok(())
        })
    }

    /// The Mac that rows without a Mac belong to, once it is noted.
    pub fn old_rows_mac(&self) -> Result<Option<String>> {
        let found = self
            .conn
            .ask("SELECT mac FROM old_rows_mac", [], |r| r.get(0));
        Ok(found.optional()?)
    }

    fn agent(&mut self, who: &Caller, page: bool) -> Result<i64> {
        let known_by = match page {
            true => PAGE.to_string(),
            false => who.known_by(),
        };
        let (project, session) = match page {
            true => (None, None),
            false => (who.project.as_deref(), who.session.as_deref()),
        };
        let found: Option<(i64, bool)> = self
            .conn
            .ask(
                "SELECT id, coalesce(?3, project) IS project AND coalesce(?4, session) IS session
                 FROM agents WHERE mac = ?1 AND known_by = ?2",
                params![who.mac.id, known_by, project, session],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, true)) = found {
            return Ok(id);
        }
        // Claude's session id is a new one after `/clear`: the newest is the one to show.
        self.whole(|s| {
            Ok(s.conn.query_row(
                "INSERT INTO agents (mac, known_by, project, workspace, session) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (mac, known_by) DO UPDATE SET project = coalesce(excluded.project, project),
                   session = coalesce(excluded.session, session)
                 RETURNING id",
                params![who.mac.id, known_by, project, who.workspace.as_ref().filter(|_| !page), session],
                |r| r.get(0),
            )?)
        })
    }

    /// Give out again what these calls read and never delivered. Only what the same Mac's calls
    /// marked, and only while that mark stands. The call stays noted with the message until it is
    /// handed out again: that is how a later look knows that it is owed ([`Store::take_back_lost`]).
    pub(crate) fn take_back(&self) -> Result<()> {
        let Some(w) = &self.working else {
            return Ok(());
        };
        for call in &w.lost {
            self.conn.execute(
                "DELETE FROM message_reads WHERE message_id IN (SELECT message_id FROM reads_by_call WHERE mac = ?1 AND call = ?2)",
                params![w.mac, call],
            )?;
        }
        Ok(())
    }

    /// Who made each item of a session, and who changed it last, by its ref. A message is `M-<id>`,
    /// and the session itself `session`. Empty where no Mac was ever noted.
    pub fn writers(&self, slug: &str) -> Result<BTreeMap<String, Written>> {
        let sid = session_id(&self.conn, slug)?;
        self.at_once(|s| {
            let mut all = BTreeMap::new();
            let own = "session_id = ?1";
            let asked = |table: &str| {
                format!("(target_kind, target_id) IN (SELECT '{}', id FROM {table} WHERE session_id = ?1)", &table[..table.len() - 1])
            };
            let changes = ["requirements", "sheets", "decisions"].map(asked).join(" OR ");
            let of_a_point = "point_id IN (SELECT id FROM points WHERE session_id = ?1)";
            for (table, name, which) in [
                ("sessions", "'session'", "id = ?1"),
                ("requirements", "'R-' || num", own),
                ("sheets", "'S-' || num", own),
                ("decisions", "'D-' || num", own),
                ("points", "'Q-' || num", own),
                ("entries", "'E-' || num", own),
                ("figures", "'F-' || num", own),
                ("messages", "'M-' || id", "session_id = ?1 AND author = 'agent'"),
                ("changes", "'change ' || id", changes.as_str()),
                ("heard", "'heard ' || id", of_a_point),
                ("withdrawals", "'withdrawal ' || id", of_a_point),
            ] {
                s.writers_in(&mut all, table, name, which, sid)?;
            }
            Ok(all)
        })
    }

    /// The same for a project's own rows: `ruling <ref>` and `question <ref>`.
    pub fn project_writers(&self, slug: &str) -> Result<BTreeMap<String, Written>> {
        let id = self
            .conn
            .ask("SELECT id FROM projects WHERE slug = ?1", [slug], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("project {slug}")))?;
        self.at_once(|s| {
            let mut all = BTreeMap::new();
            for (table, name) in [
                ("rulings", "'ruling ' || ref"),
                ("questions", "'question ' || ref"),
            ] {
                s.writers_in(&mut all, table, name, "project_id = ?1", id)?;
            }
            Ok(all)
        })
    }

    fn writers_in(
        &self,
        all: &mut BTreeMap<String, Written>,
        table: &str,
        name: &str,
        which: &str,
        id: i64,
    ) -> Result<()> {
        // Without its maker noted, it is from before, and belongs to the Mac noted for those.
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT t.name, m.id, m.name, NULL, NULL, NULL, 0
             FROM (SELECT id, {name} AS name FROM {table} WHERE {which}) t, old_rows_mac o JOIN macs m ON m.id = o.mac
             WHERE NOT EXISTS (SELECT 1 FROM written w WHERE w.kind = '{table}' AND w.item = t.id AND w.act = 'made')"
        ))?;
        for row in stmt.query_map([id], |r| Ok((r.get::<_, String>(0)?, writer(r, 1)?)))? {
            let (name, by) = row?;
            all.insert(
                name,
                Written {
                    by,
                    changed_by: None,
                },
            );
        }
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT t.name, {WRITER}, w.act = 'made'
             FROM (SELECT id, {name} AS name FROM {table} WHERE {which}) t
             JOIN written w ON w.kind = '{table}' AND w.item = t.id
             JOIN agents a ON a.id = w.agent JOIN macs m ON m.id = a.mac ORDER BY w.id"
        ))?;
        let rows = stmt.query_map([id], |r| {
            Ok((r.get::<_, String>(0)?, writer(r, 1)?, r.get::<_, bool>(7)?))
        })?;
        for row in rows {
            let (name, by, made) = row?;
            match all.get_mut(&name) {
                Some(w) if !made => w.changed_by = Some(by).filter(|b| *b != w.by),
                _ => {
                    all.insert(
                        name,
                        Written {
                            by,
                            changed_by: None,
                        },
                    );
                }
            }
        }
        Ok(())
    }

    /// Where each message from a page came from: its Mac, and whether that Mac had the right to
    /// sign off at that moment.
    pub(crate) fn page_messages(&self, sid: i64) -> Result<BTreeMap<i64, (Writer, bool)>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT x.id, {WRITER}, w.sign_off FROM messages x
             JOIN written w ON w.kind = 'messages' AND w.item = x.id AND w.sign_off IS NOT NULL
             JOIN agents a ON a.id = w.agent JOIN macs m ON m.id = a.mac WHERE x.session_id = ?1"
        ))?;
        let all = stmt.query_map([sid], |r| Ok((r.get(0)?, (writer(r, 1)?, r.get(7)?))))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }

    /// Who said what the agent is doing now.
    pub(crate) fn activity_by(&self, sid: i64) -> Result<Option<Writer>> {
        let sql = format!(
            "SELECT {WRITER} FROM written w JOIN agents a ON a.id = w.agent JOIN macs m ON m.id = a.mac
             WHERE w.kind = 'presence' AND w.item = ?1 ORDER BY w.id DESC LIMIT 1"
        );
        Ok(self.conn.ask(&sql, [sid], |r| writer(r, 0)).optional()?)
    }

    /// Who has listened to a session since `since`, and the newest moment one was heard.
    pub(crate) fn listeners(&self, sid: i64, since: &str) -> Result<Vec<(Writer, String)>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {WRITER}, l.heard_at FROM listeners l
             JOIN agents a ON a.id = l.agent JOIN macs m ON m.id = a.mac
             WHERE l.session_id = ?1 AND l.heard_at >= ?2 ORDER BY l.heard_at DESC, l.agent"
        ))?;
        let all = stmt.query_map(params![sid, since], |r| Ok((writer(r, 0)?, r.get(6)?)))?;
        Ok(all.collect::<rusqlite::Result<_>>()?)
    }
}

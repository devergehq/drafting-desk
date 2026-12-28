//! What the agent is doing right now, for the strip in the dashboard's top bar.
//!
//! Most of it is derived, so it works with an agent that never learns a new command:
//!
//! * **The queue** is what the developer sent that the agent has not read through
//!   `inbox` yet, oldest first.
//! * **In hand** is what the agent has read and not yet answered. A read item is
//!   answered when the agent posts any message after it, or changes that item or its
//!   section (an entry, figure, point, sheet, decision or requirement) at or after the
//!   moment it read it. Agents often answer a choice by writing the decision, not by
//!   saying so.
//! * **Listening** is a heartbeat: `inbox --wait` stamps the session's row on every poll.
//!   With no fresh heartbeat nothing will pick the queue up, and the strip says so.
//!
//! One part is explicit and optional: `drafting-desk activity` sets a line saying what the
//! agent is doing. Its next `say` or `activity --clear` clears it.
//!
//! All of it is agent-side state. None of it is hashed or exported, and none of it can
//! confirm anything.

use crate::util::Ask as _;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::desk::{check_message_ref, check_section, BOARD};
use crate::error::{Result, StoreError};
use crate::model::Author;
use crate::util::{format_utc, now_secs};
use crate::{session_id, Desk, MessageKind, PointState, Store, Writer};

/// A heartbeat older than this means nothing is listening. `inbox --wait` polls every
/// 750 ms, so a live listener is never close to it.
pub const LISTENING_STALE_SECS: i64 = 10;
/// An `activity` line older than this is no longer shown.
pub const ACTIVITY_STALE_SECS: i64 = 15 * 60;
/// A read item still unanswered this long after the agent read it stops counting as
/// work in hand, so an agent that died mid-task does not read "Working" forever.
pub const WORKING_CAP_SECS: i64 = 15 * 60;
/// The longest `activity` line accepted.
pub const ACTIVITY_MAX_CHARS: usize = 200;

/// The strip's headline, worked out in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityState {
    /// It has something in hand, has said what it is doing, or is picking the queue up.
    Working,
    /// Listening, nothing queued, and an open point or proposal waits on the developer.
    WaitingForYou,
    /// Listening, and nothing waits on either side.
    Idle,
    /// No fresh heartbeat and nothing in hand: what is queued will sit there.
    NotListening,
}

/// What the agent is handling now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OnItem {
    /// A section key, or `board`.
    pub section: String,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    /// The agent's own line, or what the developer sent.
    pub text: String,
    /// `activity` when the agent said so, `inbox` when it is derived from what it read.
    pub source: &'static str,
}

/// One thing the developer sent that the agent has not picked up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QueueItem {
    pub id: i64,
    pub kind: MessageKind,
    pub section: String,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    /// A one-line summary: the message, or "Chose 1b".
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Activity {
    pub state: ActivityState,
    pub on: Option<OnItem>,
    pub queue: Vec<QueueItem>,
    /// The last heartbeat, if any.
    pub listening_at: Option<String>,
    /// Whether that heartbeat is fresh.
    pub listening: bool,
    /// Who is listening, and who said what they are doing, when Macs are joined.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub listeners: Vec<Writer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said_by: Option<Writer>,
}

/// What the agent says it is doing.
#[derive(Debug, Clone, Default)]
pub struct NewActivity {
    pub text: String,
    pub section: Option<String>,
    pub reference: Option<String>,
}

type PresenceRow = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

impl Default for Activity {
    fn default() -> Self {
        Activity {
            state: ActivityState::NotListening,
            on: None,
            queue: Vec::new(),
            listening_at: None,
            listening: false,
            listeners: Vec::new(),
            said_by: None,
        }
    }
}

impl Store {
    /// Record that something is listening on this session's inbox now.
    pub fn heard_listening(&mut self, slug: &str) -> Result<()> {
        self.heard_listening_at(slug, now_secs())
    }

    /// [`Store::heard_listening`] at a given time. For tests.
    #[doc(hidden)]
    pub fn heard_listening_at(&mut self, slug: &str, secs: i64) -> Result<()> {
        let tx = crate::begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        if let Some(w) = &self.working {
            tx.execute(
                "DELETE FROM listeners WHERE session_id = ?1 AND heard_at < ?2",
                params![sid, format_utc(secs - LISTENING_STALE_SECS)],
            )?;
            tx.execute(
                "INSERT INTO listeners (session_id, run, agent, heard_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (session_id, run) DO UPDATE SET heard_at = excluded.heard_at",
                params![sid, run(w), w.agent, format_utc(secs)],
            )?;
            return tx.commit();
        }
        tx.execute(
            "INSERT INTO presence (session_id, listening_at) VALUES (?1, ?2)
             ON CONFLICT (session_id) DO UPDATE SET listening_at = excluded.listening_at",
            params![sid, format_utc(secs)],
        )?;
        tx.commit()
    }

    /// This program has stopped listening. Only known where each listener has a row of its own:
    /// otherwise the heartbeat goes stale. Waits a second at most, because it is asked to end.
    pub fn stop_listening(&mut self) -> Result<()> {
        let Some(w) = &self.working else {
            return Ok(());
        };
        self.conn.busy_timeout(std::time::Duration::from_secs(1))?;
        self.conn
            .execute("DELETE FROM listeners WHERE run = ?1", [run(w)])?;
        Ok(())
    }

    /// When something was last heard listening on this session, whoever it was. The one place that
    /// knows the two ways it is noted.
    pub(crate) fn last_heard(&self, sid: i64) -> Result<Option<String>> {
        Ok(self.conn.ask(
            "SELECT max(at) FROM (SELECT listening_at AS at FROM presence WHERE session_id = ?1
               UNION ALL SELECT heard_at FROM listeners WHERE session_id = ?1)",
            [sid],
            |r| r.get(0),
        )?)
    }

    /// The agent says what it is doing. Replaces any earlier line.
    pub fn set_activity(&mut self, slug: &str, a: NewActivity) -> Result<()> {
        self.set_activity_at(slug, a, now_secs())
    }

    /// [`Store::set_activity`] at a given time. For tests.
    #[doc(hidden)]
    pub fn set_activity_at(&mut self, slug: &str, a: NewActivity, secs: i64) -> Result<()> {
        let text = a.text.trim();
        if text.is_empty() {
            return Err(StoreError::Invalid(
                "say what you are doing, or use --clear".into(),
            ));
        }
        if text.chars().count() > ACTIVITY_MAX_CHARS {
            return Err(StoreError::Invalid(format!(
                "keep it to one line of at most {ACTIVITY_MAX_CHARS} characters"
            )));
        }
        let section = match a.section.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(BOARD) => Some(BOARD.to_string()),
            Some(s) => {
                check_section(s)?;
                Some(s.to_string())
            }
        };
        let reference = match a.reference.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(r) => Some(check_message_ref(self, slug, r)?),
        };
        let tx = crate::begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        tx.execute(
            "INSERT INTO presence (session_id, activity, activity_section, activity_ref, activity_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (session_id) DO UPDATE SET activity = excluded.activity,
               activity_section = excluded.activity_section, activity_ref = excluded.activity_ref,
               activity_at = excluded.activity_at",
            params![sid, text, section, reference, format_utc(secs)],
        )?;
        tx.commit()
    }

    /// Clear the agent's line. Its next `say` does this too.
    pub fn clear_activity(&mut self, slug: &str) -> Result<()> {
        let tx = crate::begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        clear_activity_row(&tx, sid)?;
        tx.commit()
    }

    /// The strip, worked out at `now` (seconds since the epoch) from a desk built at the
    /// same moment.
    pub(crate) fn activity_at(&self, sid: i64, desk: &Desk, now: i64) -> Result<Activity> {
        let c = &self.conn;
        let presence: Option<PresenceRow> = c
            .ask(
                "SELECT activity, activity_section, activity_ref, activity_at
                 FROM presence WHERE session_id = ?1",
                [sid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let (line, line_section, line_ref, line_at) = presence.unwrap_or((None, None, None, None));
        // Timestamps share one fixed format, so they compare as strings.
        let fresh = format_utc(now - LISTENING_STALE_SECS);
        // At one moment, or one that begins between the two would listen without a name.
        let (heard, listening_at) =
            self.at_once(|s| Ok((s.listeners(sid, &fresh)?, s.last_heard(sid)?)))?;
        let listening = listening_at.as_deref().is_some_and(|t| t >= fresh.as_str());
        let mut listeners: Vec<Writer> = Vec::new();
        for (w, _) in heard {
            if !listeners.contains(&w) {
                listeners.push(w);
            }
        }
        let line_fresh = line.is_some()
            && line_at
                .as_deref()
                .is_some_and(|t| t >= format_utc(now - ACTIVITY_STALE_SECS).as_str());

        let mut read_at = std::collections::HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT r.message_id, r.read_at FROM message_reads r
                 JOIN messages m ON m.id = r.message_id WHERE m.session_id = ?1",
            )?;
            for row in
                stmt.query_map([sid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            {
                let (id, at) = row?;
                read_at.insert(id, at);
            }
        }

        let last_agent = desk
            .messages
            .iter()
            .filter(|m| m.author == Author::Agent)
            .map(|m| m.id)
            .max();
        let cap = format_utc(now - WORKING_CAP_SECS);
        let mut queue = Vec::new();
        let mut in_hand = Vec::new();
        for m in desk
            .messages
            .iter()
            .filter(|m| m.author == Author::Developer)
        {
            let text = summary(m);
            let Some(at) = read_at.get(&m.id) else {
                queue.push(QueueItem {
                    id: m.id,
                    kind: m.kind,
                    section: m.section.clone(),
                    reference: m.reference.clone(),
                    text,
                    created_at: m.created_at.clone(),
                });
                continue;
            };
            // A choice is only ever made on an open point, so once that point is
            // resolved or withdrawn the agent has dealt with it, whatever the clock says. If it asks
            // to withdraw the point, it waits for the developer instead of writing it up.
            let point_done = m.kind == MessageKind::Choice
                && desk.points.iter().any(|p| {
                    Some(p.reference.as_str()) == m.reference.as_deref()
                        && (p.withdrawal.is_some()
                            || matches!(p.state, PointState::Resolved | PointState::Withdrawn))
                });
            let answered = last_agent.is_some_and(|a| a > m.id)
                || point_done
                || changed_since(c, sid, &m.section, m.reference.as_deref(), at)?;
            if !answered && at.as_str() >= cap.as_str() {
                in_hand.push(OnItem {
                    section: m.section.clone(),
                    reference: m.reference.clone(),
                    text,
                    source: "inbox",
                });
            }
        }

        let on = if line_fresh {
            Some(OnItem {
                section: line_section.unwrap_or_else(|| BOARD.to_string()),
                reference: line_ref,
                text: line.unwrap_or_default(),
                source: "activity",
            })
        } else {
            in_hand.first().cloned()
        };
        // Same rule as the Board's "need you": an open point or anything to confirm.
        let waits_on_developer = desk.counts.needs_you > 0
            || desk.messages.iter().any(|m| {
                m.author == Author::Agent && m.kind == MessageKind::Proposal && m.answered.is_none()
            });
        let state = if !in_hand.is_empty() || line_fresh || (listening && !queue.is_empty()) {
            ActivityState::Working
        } else if listening && waits_on_developer {
            ActivityState::WaitingForYou
        } else if listening {
            ActivityState::Idle
        } else {
            ActivityState::NotListening
        };
        Ok(Activity {
            state,
            on,
            queue,
            listening_at,
            listening,
            listeners,
            said_by: match line_fresh {
                true => self.activity_by(sid)?,
                false => None,
            },
        })
    }
}

/// What tells one `inbox --wait` from another: its call, or its process on this Mac.
fn run(w: &crate::caller::Working) -> String {
    match &w.call {
        Some(call) => call.clone(),
        None => format!("process {}", std::process::id()),
    }
}

pub(crate) fn clear_activity_row(c: &rusqlite::Connection, sid: i64) -> Result<()> {
    c.execute(
        "UPDATE presence SET activity = NULL, activity_section = NULL, activity_ref = NULL,
           activity_at = NULL WHERE session_id = ?1",
        [sid],
    )?;
    Ok(())
}

fn summary(m: &crate::Message) -> String {
    let text = match m.kind {
        // The body already reads "1b: Wire adapter. Note…".
        MessageKind::Choice if !m.body.trim().is_empty() => format!("Chose {}", m.body.trim()),
        MessageKind::Choice => format!("Chose {}", m.option.as_deref().unwrap_or("?")),
        MessageKind::Reply => {
            let v = m.verdict.map(|v| v.as_str()).unwrap_or("reply");
            format!(
                "{}{}",
                v.replace('_', " "),
                if m.body.trim().is_empty() {
                    String::new()
                } else {
                    format!(": {}", m.body.trim())
                }
            )
        }
        _ => m.body.trim().to_string(),
    };
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() > 120 {
        format!("{}…", one_line.chars().take(119).collect::<String>())
    } else {
        one_line
    }
}

/// Whether the agent changed the item a message was about, or its section, after `at`.
/// Strictly after: timestamps are to the second, and an agent reads, thinks and then
/// writes, so a change in the very second of the read is one it made before.
fn changed_since(
    c: &rusqlite::Connection,
    sid: i64,
    section: &str,
    reference: Option<&str>,
    at: &str,
) -> Result<bool> {
    // A point's own resolution counts wherever the message sat.
    if let Some(n) = reference
        .and_then(|r| r.strip_prefix("Q-").or_else(|| r.strip_prefix("q-")))
        .and_then(|n| n.parse::<i64>().ok())
    {
        let resolved: bool = c
            .prepare_cached(
                "SELECT 1 FROM points p JOIN decisions d ON d.id = p.resolved_by
                 WHERE p.session_id = ?1 AND p.num = ?2 AND d.created_at > ?3",
            )?
            .exists(params![sid, n, at])?;
        if resolved {
            return Ok(true);
        }
    }
    let changed: bool = c
        .prepare_cached(
            "SELECT 1 FROM entries WHERE session_id = ?1 AND (?2 = 'board' OR section = ?2) AND updated_at > ?3
             UNION ALL SELECT 1 FROM figures WHERE session_id = ?1 AND (?2 = 'board' OR section = ?2) AND created_at > ?3
             UNION ALL SELECT 1 FROM points WHERE session_id = ?1 AND (?2 = 'board' OR section = ?2) AND created_at > ?3
             UNION ALL SELECT 1 FROM sheets WHERE session_id = ?1 AND (?2 = 'board' OR section = ?2) AND created_at > ?3
             UNION ALL SELECT 1 FROM decisions d WHERE d.session_id = ?1 AND d.created_at > ?3
               AND (?2 IN ('board', 'decisions')
                    OR d.id IN (SELECT resolved_by FROM points WHERE session_id = ?1 AND section = ?2))
             UNION ALL SELECT 1 FROM requirements WHERE session_id = ?1 AND ?2 IN ('board', 'requirements') AND created_at > ?3
             UNION ALL SELECT 1 FROM amendments a JOIN requirements r ON r.id = a.requirement_id
               WHERE r.session_id = ?1 AND ?2 IN ('board', 'requirements') AND a.created_at > ?3",
        )?
        .exists(params![sid, section, at])?;
    Ok(changed)
}

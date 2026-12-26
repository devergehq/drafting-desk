//! One press, one record, also when nobody heard the answer.
//!
//! The desk can stop, or be slow, after it recorded what the developer sent and before the
//! page has its answer. The page then says that it does not know, and the developer sends it
//! again. Each press has a number of its own, and a press sent again keeps it: the desk notes
//! the number in the same transaction as what it records, so a repeat finds the first answer
//! and records nothing, also after a restart.
//!
//! That holds only while the first one still counts. Where one answer replaces another (an
//! option chosen, a reply), recording an answer ends the numbers of those before it, from any
//! window: A, then B, then A again is a new A, whatever number it carries.

use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{Result, StoreError};
use crate::Store;

/// How long a number is remembered. A page keeps one only while it is open.
const KEPT_SECS: i64 = 7 * 24 * 60 * 60;

/// Where a press counts, by a name of its own.
pub struct Place {
    pub name: String,
    /// The places whose earlier presses no longer count once this one is recorded. With its own
    /// name among them, only the last press counts there.
    pub ends: Vec<String>,
}

impl Store {
    /// Do `act` for this press, unless it was done: then return what it returned, and `true`.
    /// `what` is all that was asked, so that a number can't be used for something else. What is
    /// refused is not noted, and may be tried again. Without a number, `act` is always done.
    pub fn once(
        &mut self,
        press: Option<&str>,
        at: &Place,
        what: &str,
        act: impl FnOnce(&mut Store) -> Result<Value>,
    ) -> Result<(Value, bool)> {
        let fits = |c: char| c.is_ascii_alphanumeric() || c == '-';
        if press.is_some_and(|p| !(16..=64).contains(&p.len()) || !p.chars().all(fits)) {
            return Err(StoreError::Invalid(
                "a press needs a number of 16 to 64 letters and digits".into(),
            ));
        }
        let what = format!(
            "{:x}",
            Sha256::digest(format!("{}\n{what}", at.name).as_bytes())
        );
        self.whole(|s| {
            let done: Option<(String, String)> = s
                .conn
                .query_row(
                    "SELECT what, answer FROM presses WHERE id = ?1",
                    params![press],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((before, answer)) = done {
                if before != what {
                    return Err(StoreError::Invalid(
                        "this press was already used for something else".into(),
                    ));
                }
                return Ok((serde_json::from_str(&answer)?, true));
            }
            let answer = act(s)?;
            for place in &at.ends {
                s.conn
                    .execute("DELETE FROM presses WHERE place = ?1", params![place])?;
            }
            if let Some(press) = press {
                s.conn.execute(
                    "INSERT INTO presses (id, place, what, answer, at)
                     VALUES (?1, ?2, ?3, ?4, unixepoch())",
                    params![press, at.name, what, answer.to_string()],
                )?;
            }
            s.conn.execute(
                "DELETE FROM presses WHERE at < unixepoch() - ?1",
                params![KEPT_SECS],
            )?;
            Ok((answer, false))
        })
    }
}

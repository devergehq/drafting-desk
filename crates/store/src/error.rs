use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("not found: {0}")]
    NotFound(String),

    /// The rule the whole package rests on: nothing gets onto the desk unless it answers
    /// at least one requirement.
    #[error("a {0} must link to at least one requirement; pass --req R-n")]
    NoRequirementLink(&'static str),

    #[error("{0} is not a requirement in this session")]
    UnknownRequirement(String),

    #[error("{0} has been withdrawn and cannot be linked")]
    RequirementWithdrawn(String),

    #[error("{0} is {1} and cannot be changed; record a new item that supersedes it")]
    NotLive(String, &'static str),

    #[error("confirm these requirements first: {}", .0.join(", "))]
    RequirementsUnconfirmed(Vec<String>),

    #[error("{0} changed since you looked at it; reload and check it again")]
    Changed(String),

    /// A closed session is read-only to agents, and to the dashboard until it is reopened.
    #[error("session {slug} is closed ({outcome} {date}); ask the developer to reopen it")]
    Closed {
        slug: String,
        outcome: &'static str,
        date: String,
    },

    /// The store was written by a newer version. Nothing was changed.
    #[error("this store is version {found}, and Drafting Desk {} reads up to {}. Nothing was changed. Update Drafting Desk.", env!("CARGO_PKG_VERSION"), crate::schema::SCHEMA_VERSION)]
    Newer { found: i64 },

    /// A newer version upgraded the store after this program opened it. Nothing was written.
    #[error("Drafting Desk was updated while this command was running. Start it again.")]
    Upgraded,

    /// The agent that a command waits for has ended, so what it was about to give out stays unread.
    #[error("The agent that started this command has ended, so nobody is listening here. What was unread stays unread. Start it again to go on listening.")]
    NobodyWaits,

    /// What an export would have written holds what looks like a key or a mail address. The
    /// text says what and where, and never the value.
    #[error("Nothing was exported. {found} Take it out, or if the developer says that exactly this may stay, export with --accept-findings {code}.")]
    Findings { found: String, code: String },

    #[error("{0}")]
    Invalid(String),

    /// Which item of a list the error is about.
    #[error("{0}: {1}")]
    At(String, Box<StoreError>),

    #[error("database: {0}")]
    Sql(#[from] rusqlite::Error),

    #[error("file system: {0}")]
    Io(#[from] std::io::Error),

    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

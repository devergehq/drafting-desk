//! What a refusal of the store says to a session that called a tool. The store's own words are
//! for the commands: they name options, and say "the developer" for the user.

use drafting_desk_store::StoreError;

/// Words of the store that name an option or a command, and what a tool says instead.
/// A test sees that the store still says each of them.
const INSTEAD: [(&str, &str); 8] = [
    (
        "Ask on the desk, or record what they said in the conversation with `point heard`.",
        "Ask on the desk, or note what they said in the conversation with the command \
         `drafting-desk point heard`.",
    ),
    ("--pr must be", "it must be"),
    (
        "vary it with --ruling (a ruling recorded in the project), or use --cause spec when the \
         spec itself changed",
        "a tool can't change it. Use the command `drafting-desk req amend`",
    ),
    (
        "say why it is done, e.g. --reason \"PR #18 merged\"",
        "say why it is done in `reason`, such as: PR #18 merged",
    ),
    (
        "say what you are doing, or use --clear",
        "say what you are doing in `working_on`",
    ),
    ("link requirements with --req", "name requirements in `req`"),
    ("The developer", "The user"),
    ("the developer", "the user"),
];

/// Whether the store refused, rather than failed.
pub(super) fn is_refusal(error: &StoreError) -> bool {
    match error {
        StoreError::At(_, inner) => is_refusal(inner),
        StoreError::Sql(_) | StoreError::Io(_) | StoreError::Json(_) => false,
        _ => true,
    }
}

pub(super) fn for_a_tool(error: &StoreError) -> String {
    match error {
        StoreError::At(place, inner) => format!("`{place}`: {}", for_a_tool(inner)),
        StoreError::NoRequirementLink(kind) => {
            format!("a {kind} answers at least one requirement: name it in `req`, such as R-2")
        }
        StoreError::Upgraded => {
            "Drafting Desk was updated while this ran. Call the tool again.".into()
        }
        StoreError::Findings { found, .. } => format!(
            "Nothing was exported. {found} Take it out. No tool lets it through: whether it may \
             stay is the user's to say."
        ),
        other => {
            let mut said = other.to_string();
            // `--chosen "B: …"` names the option that the user chose.
            if let Some((before, after)) = said.split_once("Write it as `--chosen \"") {
                if let Some((option, _)) = after.split_once(": …\"`") {
                    said = format!("{before}Put it into `chosen.label`: {option}.");
                }
            }
            for (words, instead) in INSTEAD {
                said = said.replace(words, instead);
            }
            said
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_still_says_each_of_these_words() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../store/src");
        let mut said = String::new();
        for file in std::fs::read_dir(folder).unwrap() {
            let code = std::fs::read_to_string(file.unwrap().path()).unwrap();
            // A text that goes on in the next line, and quotes in a text.
            let mut parts = code.split("\\\n");
            said += parts.next().unwrap();
            for part in parts {
                said += part.trim_start();
            }
        }
        let said = said.replace("\\\"", "\"");
        for (words, _) in INSTEAD {
            assert!(said.contains(words), "the store no longer says: {words}");
        }
        assert!(said.contains("Write it as `--chosen \"{0}: …\"`."));
    }
}

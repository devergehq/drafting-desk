//! Which messages count as read, and what `again` gives.

use drafting_desk_store::*;

fn session() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Tram stops".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: Tier::Lite,
            area: None,
        })
        .unwrap()
        .slug;
    (s, slug)
}

fn write(s: &mut Store, slug: &str, body: &str) {
    let say = DeveloperMessage::Say {
        section: "board".into(),
        reference: None,
        body: body.into(),
    };
    s.developer_says(slug, say).unwrap();
}

fn bodies(m: &[Message]) -> Vec<&str> {
    m.iter().map(|m| m.body.as_str()).collect()
}

/// Giving out too much is fine, too little is not.
#[test]
fn again_gives_the_last_look_and_never_less() {
    let (mut s, slug) = session();
    assert!(s.inbox_again(&slug).unwrap().messages.is_empty());
    let at = util::now_secs();
    write(&mut s, &slug, "one");
    s.inbox_at(&slug, at - 60).unwrap();
    write(&mut s, &slug, "two");
    assert_eq!(bodies(&s.inbox_at(&slug, at).unwrap()), ["two"]);
    write(&mut s, &slug, "three");
    for _ in 0..2 {
        let again = s.inbox_again(&slug).unwrap();
        assert_eq!((bodies(&again.messages), again.left), (vec!["two"], 1));
    }
    // Within the same second, the two looks come back together.
    assert_eq!(bodies(&s.inbox_at(&slug, at).unwrap()), ["three"]);
    let again = s.inbox_again(&slug).unwrap();
    assert_eq!(bodies(&again.messages), ["two", "three"]);
    // A look that found nothing takes nothing away from it.
    assert!(s.inbox_at(&slug, at + 60).unwrap().is_empty());
    assert_eq!(
        bodies(&s.inbox_again(&slug).unwrap().messages),
        ["two", "three"]
    );
}

#[test]
fn again_holds_when_the_clock_was_set_back() {
    let (mut s, slug) = session();
    let at = util::now_secs();
    write(&mut s, &slug, "before");
    s.inbox_at(&slug, at).unwrap();
    write(&mut s, &slug, "after");
    s.inbox_at(&slug, at - 3_600).unwrap();
    let again = s.inbox_again(&slug).unwrap();
    assert!(bodies(&again.messages).contains(&"after"));
}

#[test]
fn another_session_is_not_mixed_in() {
    let (mut s, slug) = session();
    write(&mut s, &slug, "here");
    let other = s
        .create_session(NewSession {
            title: "Other".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: Tier::Lite,
            area: None,
        })
        .unwrap()
        .slug;
    write(&mut s, &other, "there");
    s.inbox(&slug).unwrap();
    s.inbox_at(&other, util::now_secs() + 60).unwrap();
    assert_eq!(bodies(&s.inbox_again(&slug).unwrap().messages), ["here"]);
    assert_eq!(s.unread(&other).unwrap(), 0);
}

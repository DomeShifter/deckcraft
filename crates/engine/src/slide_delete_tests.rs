//! Which Delete and Cut take a slide: only one that names slides, and never while a master is edited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;

use crate::tools::Mods;
use crate::{Session, Target};

/// Three slides, the second picked as a click in the list of slides picks it.
fn three() -> Session {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.go", &json!({"index": 1})).unwrap();
    assert_eq!(s.doc().unwrap().selection.slides.len(), 1);
    s
}

fn count(s: &Session) -> usize {
    s.doc().unwrap().doc.slides.len()
}

#[test]
fn delete_with_nothing_picked_keeps_the_slides() {
    let mut s = three();
    s.execute("edit.delete", &json!({})).unwrap();
    s.key("Delete", Mods::default()).unwrap();
    let _ = s.key("Backspace", Mods::default());
    assert_eq!(count(&s), 3);
    s.execute("edit.delete", &json!({"scope": "slides"})).unwrap();
    assert_eq!(count(&s), 2);
}

#[test]
fn cut_with_nothing_picked_keeps_the_slides_and_what_was_copied() {
    let mut s = three();
    s.execute("edit.copy", &json!({"scope": "slides"})).unwrap();
    assert_eq!(s.clipboard.slides.len(), 1);
    let v = s.execute("edit.cut", &json!({})).unwrap();
    assert_eq!((count(&s), s.clipboard.slides.len()), (3, 1));
    assert!(v.get("text").is_none(), "nothing for the system clipboard");
    s.execute("edit.cut", &json!({"scope": "slides"})).unwrap();
    assert_eq!(count(&s), 2);
}

#[test]
fn no_slide_goes_while_a_master_is_edited() {
    let mut s = three();
    s.execute("view.slideMaster", &json!({"master": 0})).unwrap();
    assert_ne!(s.doc().unwrap().selection.target, Target::Slides);
    for (id, p) in [
        ("slide.delete", json!({})),
        ("edit.delete", json!({})),
        ("edit.delete", json!({"scope": "slides"})),
        ("edit.cut", json!({})),
        ("edit.cut", json!({"scope": "slides"})),
    ] {
        let _ = s.execute(id, &p);
        assert_eq!(count(&s), 3, "{id} {p}");
    }
}

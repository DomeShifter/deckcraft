//! Speaker notes are part of the presentation while they are typed, and Delete and Cut take a slide
//! only from somebody who works in the list of slides.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use serde_json::json;

use super::{Services, SlideApp, ViewMode};
use crate::Session;

type Harness = egui_kittest::Harness<'static, SlideApp>;
/// What the page was handed to save.
type Saves = Rc<RefCell<Vec<Vec<u8>>>>;

/// A deck of `slides` slides, the first one shown; the page keeps what it is handed to save.
fn deck(slides: usize) -> (Harness, Saves) {
    let saves: Saves = Rc::default();
    let kept = saves.clone();
    let services = Services {
        host_save: Some(Box::new(move |_: &str, bytes: &[u8], _: bool| {
            kept.borrow_mut().push(bytes.to_vec());
            Ok(())
        })),
        ..Default::default()
    };
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).with_step_dt(0.05).build_ui_state(
        |ui, app: &mut SlideApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        SlideApp::new(Session::with_new(), services),
    );
    h.run_steps(2);
    for _ in 1..slides {
        h.state_mut().run("slide.new", json!({})).unwrap();
    }
    h.state_mut().run("slide.go", json!({"index": 0})).unwrap();
    h.run_steps(3);
    (h, saves)
}

fn notes(h: &Harness, slide: usize) -> String {
    h.state().session.active().unwrap().doc.slides[slide].notes_text()
}

fn count(h: &Harness) -> usize {
    h.state().session.active().unwrap().doc.slides.len()
}

fn shapes(h: &Harness) -> usize {
    h.state().session.active().unwrap().shapes().len()
}

fn steps(h: &Harness) -> usize {
    h.state().session.active().unwrap().history.undo.len()
}

fn key(h: &mut Harness, key: Key, modifiers: Modifiers, repeat: bool) {
    h.event(Event::Key { key, physical_key: None, pressed: true, repeat, modifiers });
    h.run_steps(1);
}

fn delete(h: &mut Harness) {
    key(h, Key::Delete, Modifiers::NONE, false);
    h.event(Event::Key { key: Key::Delete, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// Press and release end a frame each, as in a browser.
fn click(h: &mut Harness, pos: Pos2) {
    h.event(Event::PointerMoved(pos));
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

/// The first slide in the list of slides.
fn in_list(h: &Harness) -> Pos2 {
    pos2(h.state().ui.thumbs_width / 2.0, h.state().slide_rect.unwrap().min.y.max(200.0))
}

/// Beside the slide: nothing is picked there.
fn beside_slide(h: &Harness) -> Pos2 {
    let r = h.state().slide_rect.unwrap();
    pos2(r.max.x + 6.0, r.center().y)
}

fn notes_box() -> egui::Id {
    egui::Id::unique("notes_edit")
}

fn write(h: &mut Harness) {
    h.ctx.memory_mut(|m| m.request_focus(notes_box()));
    h.run_steps(2);
    assert!(h.ctx.memory(|m| m.has_focus(notes_box())), "the notes box has the keyboard");
}

fn letters(h: &mut Harness, text: &str) {
    for c in text.chars() {
        h.event(Event::Text(c.to_string()));
        h.run_steps(1);
    }
}

fn caret(h: &Harness, id: egui::Id) -> usize {
    egui::text_edit::TextEditState::load(&h.ctx, id).unwrap().cursor.char_range().unwrap().primary.index.0
}

/// A rectangle on the slide, picked.
fn rect(h: &mut Harness) {
    h.state_mut().run("shape.insert", json!({"preset": "rect", "rect": [300, 200, 200, 100]})).unwrap();
    h.state_mut().run("text.exit", json!({})).unwrap();
    h.run_steps(2);
    let sel = &h.state().session.active().unwrap().selection;
    assert!(sel.shapes.len() == 1 && sel.text.is_none(), "the rectangle is picked, not its words");
}

#[test]
fn typed_notes_are_in_the_presentation_while_the_box_has_the_keyboard() {
    let (mut h, _) = deck(1);
    h.state_mut().save();
    h.run_steps(1);
    assert!(!h.state().session.active().unwrap().is_dirty());
    write(&mut h);
    letters(&mut h, "hello");
    assert!(h.ctx.memory(|m| m.has_focus(notes_box())));
    assert_eq!(notes(&h, 0), "hello");
    assert!(h.state().session.active().unwrap().is_dirty(), "the page knows of it at once");
}

#[test]
fn a_stretch_of_typing_is_one_undo_step_and_a_pause_starts_another() {
    let (mut h, _) = deck(1);
    let before = steps(&h);
    write(&mut h);
    letters(&mut h, "one");
    assert_eq!(steps(&h), before + 1, "three letters, one step");
    // Three seconds.
    h.run_steps(60);
    letters(&mut h, " two");
    assert_eq!(steps(&h), before + 2);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(notes(&h, 0), "one");
    assert_eq!(h.state().notes_buf.2.text, "one", "the box shows what the presentation has");
    letters(&mut h, "!");
    assert_eq!(notes(&h, 0), "one!", "typing goes on where the box stands");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(notes(&h, 0), "one");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(notes(&h, 0), "");
}

/// Something else changed between two letters: undoing the letters after it leaves it alone.
#[test]
fn another_edit_ends_the_stretch() {
    let (mut h, _) = deck(1);
    write(&mut h);
    letters(&mut h, "a");
    let had = shapes(&h);
    h.state_mut().run("shape.insert", json!({"preset": "rect", "rect": [10, 10, 50, 50]})).unwrap();
    h.ctx.memory_mut(|m| m.request_focus(notes_box()));
    h.run_steps(2);
    letters(&mut h, "b");
    assert_eq!(notes(&h, 0), "ab");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(1);
    assert_eq!((notes(&h, 0).as_str(), shapes(&h)), ("a", had + 1));
}

/// On to the next slide without a pause: undo takes back the words there, not those on both.
#[test]
fn typing_on_another_slide_is_a_step_of_its_own() {
    let (mut h, _) = deck(2);
    h.state_mut().run("slide.go", json!({"index": 0})).unwrap();
    write(&mut h);
    letters(&mut h, "a");
    h.state_mut().run("slide.go", json!({"index": 1})).unwrap();
    write(&mut h);
    letters(&mut h, "b");
    assert_eq!((notes(&h, 0).as_str(), notes(&h, 1).as_str()), ("a", "b"));
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(1);
    assert_eq!((notes(&h, 0).as_str(), notes(&h, 1).as_str()), ("a", ""));
}

/// A colleague's words before the caret move it along; words after it leave it where it is.
#[test]
fn the_caret_stays_at_its_words_when_the_notes_change_under_it() {
    let (mut h, _) = deck(1);
    h.state_mut().run("slide.notes", json!({"text": "red blue"})).unwrap();
    write(&mut h);
    key(&mut h, Key::End, Modifiers::COMMAND, false);
    for _ in 0..4 {
        key(&mut h, Key::ArrowLeft, Modifiers::NONE, false);
    }
    assert_eq!(caret(&h, notes_box()), 4);
    h.state_mut().run("slide.notes", json!({"text": "red blue green"})).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().notes_buf.2.text, "red blue green");
    assert_eq!(caret(&h, notes_box()), 4);
    h.state_mut().run("slide.notes", json!({"text": "dark red blue green"})).unwrap();
    h.run_steps(2);
    assert_eq!(caret(&h, notes_box()), 9);
    letters(&mut h, "x");
    assert_eq!(notes(&h, 0), "dark red xblue green");
}

#[test]
fn ctrl_s_in_the_notes_box_saves_the_letters_typed_with_it() {
    let (mut h, saves) = deck(1);
    write(&mut h);
    letters(&mut h, "not");
    h.input_mut().events.extend([
        Event::Text("e".into()),
        Event::Key { key: Key::S, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND },
    ]);
    h.run_steps(2);
    let saves = saves.borrow();
    assert_eq!(saves.len(), 1, "saved once");
    let mut s = Session::new();
    let data = deckcraft_engine::cmd::base64_encode(&saves[0]);
    s.execute("file.openBytes", &json!({"name": "saved.deckcraft", "data": data})).unwrap();
    assert_eq!(s.doc().unwrap().doc.slides[0].notes_text(), "note");
    assert!(h.ctx.memory(|m| m.has_focus(notes_box())), "and typing can go on");
}

/// The box is one field for all slides: its own undo must not carry one slide's words to another.
#[test]
fn undo_in_the_box_never_brings_another_slides_notes() {
    let (mut h, _) = deck(2);
    h.state_mut().run("slide.notes", json!({"index": 1, "text": "second"})).unwrap();
    write(&mut h);
    letters(&mut h, "first");
    h.run_steps(60);
    h.state_mut().run("slide.go", json!({"index": 1})).unwrap();
    write(&mut h);
    for _ in 0..4 {
        key(&mut h, Key::Z, Modifiers::COMMAND, false);
    }
    assert_eq!((notes(&h, 0).as_str(), notes(&h, 1).as_str()), ("first", "second"));
}

#[test]
fn the_notes_page_keeps_what_is_typed_too() {
    let (mut h, _) = deck(2);
    h.state_mut().run("view.notesPage", json!({})).unwrap();
    h.run_steps(2);
    let id = egui::Id::unique(("notespage-edit", 0usize));
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(2);
    let before = steps(&h);
    letters(&mut h, "page");
    assert!(h.ctx.memory(|m| m.has_focus(id)));
    assert_eq!((notes(&h, 0).as_str(), steps(&h)), ("page", before + 1));
}

/// The outline's title and text boxes had the same fault as the notes.
#[test]
fn the_outline_keeps_what_is_typed_too() {
    let (mut h, _) = deck(1);
    h.state_mut().run("view.outline", json!({})).unwrap();
    h.run_steps(2);
    use egui_kittest::kittest::Queryable as _;
    h.get_by(|n| n.role() == egui::accesskit::Role::TextInput && n.placeholder() == Some("Slide title")).focus();
    h.run_steps(2);
    let before = steps(&h);
    letters(&mut h, "Plan");
    assert_eq!(h.state().session.active().unwrap().doc.slides[0].title(), "Plan");
    assert_eq!(steps(&h), before + 1);
}

#[test]
fn delete_after_the_object_has_gone_leaves_the_slide() {
    let (mut h, _) = deck(3);
    rect(&mut h);
    let had = shapes(&h);
    delete(&mut h);
    assert_eq!(shapes(&h), had - 1);
    delete(&mut h);
    for _ in 0..3 {
        key(&mut h, Key::Delete, Modifiers::NONE, true);
    }
    key(&mut h, Key::Backspace, Modifiers::NONE, false);
    assert_eq!((count(&h), shapes(&h)), (3, had - 1));
}

/// The list was used first, then an object was picked with the keyboard: the list is left.
#[test]
fn an_object_picked_after_the_list_was_used_leaves_the_list() {
    let (mut h, _) = deck(3);
    let p = in_list(&h);
    click(&mut h, p);
    rect(&mut h);
    delete(&mut h);
    delete(&mut h);
    assert_eq!(count(&h), 3);
}

#[test]
fn delete_in_the_list_takes_the_slide_once_however_long_the_key_is_held() {
    let (mut h, _) = deck(4);
    rect(&mut h);
    let p = in_list(&h);
    click(&mut h, p);
    assert!(h.state().session.active().unwrap().selection.shapes.is_empty());
    key(&mut h, Key::Delete, Modifiers::NONE, false);
    assert_eq!(count(&h), 3, "working in the list, Delete takes the slide");
    for _ in 0..5 {
        key(&mut h, Key::Delete, Modifiers::NONE, true);
    }
    assert_eq!(count(&h), 3, "the key held down takes no more");
    h.event(Event::Key { key: Key::Delete, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(1);
    delete(&mut h);
    assert_eq!(count(&h), 2, "pressed again, it takes the next");
}

#[test]
fn cut_takes_a_slide_only_in_the_list() {
    let (mut h, _) = deck(3);
    let p = beside_slide(&h);
    click(&mut h, p);
    h.event(Event::Cut);
    h.run_steps(2);
    assert_eq!(count(&h), 3, "nothing picked, nothing cut");
    let p = in_list(&h);
    click(&mut h, p);
    h.event(Event::Cut);
    h.run_steps(2);
    assert_eq!(count(&h), 2);
}

/// Edit > Delete and Edit > Cut run the command without saying what: what the person works in decides.
#[test]
fn the_menus_delete_follows_what_the_person_works_in() {
    for id in ["edit.delete", "edit.cut"] {
        let (mut h, _) = deck(3);
        let p = beside_slide(&h);
        click(&mut h, p);
        h.state_mut().run(id, json!({})).unwrap();
        assert_eq!(count(&h), 3, "{id} beside the slide");
        let p = in_list(&h);
        click(&mut h, p);
        h.state_mut().run(id, json!({})).unwrap();
        assert_eq!(count(&h), 2, "{id} in the list");
        // Its name says what it takes.
        let p = beside_slide(&h);
        click(&mut h, p);
        h.state_mut().run("slide.delete", json!({})).unwrap();
        assert_eq!(count(&h), 1);
    }
}

#[test]
fn no_slide_goes_while_the_theme_is_edited() {
    for list_first in [false, true] {
        let (mut h, _) = deck(3);
        if list_first {
            let p = in_list(&h);
            click(&mut h, p);
        }
        h.state_mut().run("view.slideMaster", json!({"master": 0})).unwrap();
        h.run_steps(2);
        for _ in 0..3 {
            delete(&mut h);
        }
        h.event(Event::Cut);
        h.run_steps(2);
        let p = in_list(&h);
        click(&mut h, p);
        delete(&mut h);
        let _ = h.state_mut().run("edit.delete", json!({}));
        let _ = h.state_mut().run("edit.cut", json!({"scope": "slides"}));
        let _ = h.state_mut().run("slide.delete", json!({}));
        assert_eq!(count(&h), 3, "list used first: {list_first}");
    }
}

/// In the grid the slides are what one works in, also when an object was picked before.
#[test]
fn in_the_grid_delete_takes_the_slide_not_an_object_out_of_sight() {
    let (mut h, _) = deck(3);
    rect(&mut h);
    let had = shapes(&h);
    h.state_mut().run("view.sorter", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().ui.view, ViewMode::Sorter);
    delete(&mut h);
    assert_eq!(count(&h), 2);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!((count(&h), shapes(&h)), (3, had), "the object is still there");
}

/// The alt text box of the format pane had the same fault.
#[test]
fn alt_text_is_kept_while_it_is_typed() {
    use egui_kittest::kittest::Queryable as _;
    let (mut h, _) = deck(1);
    rect(&mut h);
    h.state_mut().ui.pane = Some("format".into());
    h.state_mut().ui.format_tab = "size".into();
    h.run_steps(2);
    h.get_by(|n| n.role() == egui::accesskit::Role::MultilineTextInput && n.placeholder() == Some("Alt text")).focus();
    h.run_steps(2);
    let before = steps(&h);
    letters(&mut h, "Sun");
    assert_eq!(h.state().session.active().unwrap().selected_shapes()[0].descr, "Sun");
    assert_eq!(steps(&h), before + 1);
}

/// Two text boxes under the title, the title and the first bold and 40 pt, with the outline open.
fn outline_of_two_boxes() -> Harness {
    use deckcraft_model::text::{RunProps, TextBody};
    let (mut h, _) = deck(1);
    for (y, words) in [(200, "First"), (350, "Second")] {
        h.state_mut().run("insert.textBox", json!({"rect": [100, y, 400, 60], "text": words})).unwrap();
        h.state_mut().run("text.exit", json!({})).unwrap();
    }
    let look = RunProps { bold: Some(true), size: Some(40.0), ..Default::default() };
    let st = h.state_mut().session.active_mut().unwrap();
    let slide = &mut std::sync::Arc::make_mut(&mut st.doc).slides[0];
    let slide = std::sync::Arc::make_mut(slide);
    let title = slide.shapes.iter_mut().find(|x| x.ph_type().is_some_and(|k| k.is_title())).unwrap();
    title.text = Some(TextBody::from_text("Name"));
    for sh in &mut slide.shapes {
        for r in sh.text.iter_mut().flat_map(|b| &mut b.paragraphs).flat_map(|p| &mut p.runs) {
            if ["Name", "First"].contains(&r.text.as_str()) {
                r.props = look.clone();
            }
        }
    }
    h.state_mut().run("view.outline", json!({})).unwrap();
    h.run_steps(2);
    h
}

/// The slide's texts, each with its bold and size.
fn looks(h: &Harness) -> Vec<(String, Option<bool>, Option<f64>)> {
    let slide = &h.state().session.active().unwrap().doc.slides[0];
    let of = |b: &deckcraft_model::text::TextBody| {
        let r = b.paragraphs.first().and_then(|p| p.runs.first().map(|r| &r.props).or(Some(&p.end_props))).cloned().unwrap_or_default();
        (b.text(), r.bold, r.size)
    };
    slide
        .shapes
        .iter()
        .filter(|x| !x.ph_type().is_some_and(|k| k.is_footer_kind()))
        .filter_map(|x| x.text.as_ref())
        .map(of)
        .filter(|x| !x.0.is_empty())
        .collect()
}

/// Into the outline field that reads `words`: pick it all, delete it.
fn empty_field(h: &mut Harness, words: &str) {
    use egui_kittest::kittest::Queryable as _;
    h.get_by(|n| {
        matches!(n.role(), egui::accesskit::Role::TextInput | egui::accesskit::Role::MultilineTextInput) && n.value().as_deref() == Some(words)
    })
    .focus();
    h.run_steps(2);
    key(h, Key::A, Modifiers::COMMAND, false);
    key(h, Key::Backspace, Modifiers::NONE, false);
    h.run_steps(3);
}

/// An emptied text stays under the hands of the person who types: the next words are its words,
/// not those of the box below it, and look as it did.
#[test]
fn an_emptied_outline_text_takes_the_next_words_and_keeps_its_look() {
    let mut h = outline_of_two_boxes();
    let look = |words: &str| (words.to_string(), Some(true), Some(40.0));
    let second = ("Second".to_string(), None, None);
    assert_eq!(looks(&h), [look("Name"), look("First"), second.clone()]);
    empty_field(&mut h, "First");
    assert_eq!(looks(&h), [look("Name"), second.clone()], "it is empty on the slide too");
    letters(&mut h, "New");
    assert_eq!(looks(&h), [look("Name"), look("New"), second]);
}

#[test]
fn an_emptied_outline_title_keeps_its_look() {
    let mut h = outline_of_two_boxes();
    empty_field(&mut h, "Name");
    letters(&mut h, "New");
    assert_eq!(looks(&h)[0], ("New".to_string(), Some(true), Some(40.0)));
}

/// Undo in the alt text box of one object never brings back the words of another.
#[test]
fn undo_in_the_alt_text_stays_with_its_object() {
    use egui_kittest::kittest::Queryable as _;
    let (mut h, _) = deck(1);
    rect(&mut h);
    rect(&mut h);
    let ids: Vec<u32> = h.state().session.active().unwrap().shapes().iter().rev().take(2).map(|x| x.id.0).collect();
    h.state_mut().ui.pane = Some("format".into());
    h.state_mut().ui.format_tab = "size".into();
    for (id, words) in ids.iter().zip(["Sun", "Moon"]) {
        h.state_mut().run("edit.select", json!({"ids": [id]})).unwrap();
        h.run_steps(2);
        h.get_by(|n| n.role() == egui::accesskit::Role::MultilineTextInput && n.placeholder() == Some("Alt text")).focus();
        h.run_steps(2);
        letters(&mut h, words);
        h.run_steps(30);
    }
    for _ in 0..6 {
        key(&mut h, Key::Z, Modifiers::COMMAND, false);
        h.run_steps(2);
        let alt = h.state().session.active().unwrap().shapes().iter().find(|x| x.id.0 == ids[1]).unwrap().descr.clone();
        assert!("Moon".starts_with(&alt), "the second object reads {alt:?}");
    }
}

/// A .pptx file numbers the objects of each slide afresh: here both titles are object 2.
fn two_slides_from_a_file() -> Harness {
    use deckcraft_engine::cmd::file::{open_presentation, save_bytes};
    let (mut h, _) = deck(2);
    let mut doc = (*h.state().session.active().unwrap().doc).clone();
    for (slide, words) in doc.slides.iter_mut().zip(["One", "Two"]) {
        let slide = std::sync::Arc::make_mut(slide);
        let old = slide.shapes.iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).unwrap().id;
        slide.shapes.retain(|x| x.id == old);
        slide.shapes[0].id = deckcraft_model::ShapeId(2);
        slide.shapes[0].text = Some(deckcraft_model::text::TextBody::from_text(words));
    }
    let file = save_bytes(&doc, "pptx").unwrap();
    let doc = open_presentation("two.pptx", &file).unwrap();
    assert!(doc.slides.iter().all(|s| s.shapes[0].id.0 == 2), "the file's own numbers");
    h.state_mut().session.active_mut().unwrap().doc = std::sync::Arc::new(doc);
    h.run_steps(3);
    h
}

fn titles(h: &Harness) -> [String; 2] {
    let slides = &h.state().session.active().unwrap().doc.slides;
    [slides[0].title(), slides[1].title()]
}

/// Words typed in one slide's title and at once in the next one's are two undo steps, though both
/// titles have the same number: Undo never takes back words on a slide that is out of sight.
#[test]
fn titles_with_the_same_number_on_two_slides_are_two_undo_steps() {
    use egui_kittest::kittest::Queryable as _;
    let mut h = two_slides_from_a_file();
    h.state_mut().run("view.outline", json!({})).unwrap();
    h.run_steps(2);
    let before = steps(&h);
    for words in ["One", "Two"] {
        h.get_by(|n| n.role() == egui::accesskit::Role::TextInput && n.value().as_deref() == Some(words)).focus();
        h.run_steps(2);
        key(&mut h, Key::End, Modifiers::NONE, false);
        letters(&mut h, "x");
    }
    assert_eq!(titles(&h), ["Onex", "Twox"]);
    assert_eq!(steps(&h), before + 2);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(titles(&h), ["Onex", "Two"]);
}

/// Alt text for object 2 of the first slide and then of the second, `rest` frames after each.
fn alt_text_on_both_slides(rest: usize) -> Harness {
    use egui_kittest::kittest::Queryable as _;
    let mut h = two_slides_from_a_file();
    h.state_mut().ui.pane = Some("format".into());
    h.state_mut().ui.format_tab = "size".into();
    for (slide, words) in ["Sun", "Moon"].into_iter().enumerate() {
        h.state_mut().run("slide.go", json!({"index": slide})).unwrap();
        h.state_mut().run("edit.select", json!({"ids": [2]})).unwrap();
        h.run_steps(2);
        h.get_by(|n| n.role() == egui::accesskit::Role::MultilineTextInput && n.placeholder() == Some("Alt text")).focus();
        h.run_steps(2);
        letters(&mut h, words);
        h.run_steps(rest);
    }
    assert_eq!(alts(&h), ["Sun", "Moon"]);
    h
}

fn alts(h: &Harness) -> Vec<String> {
    h.state().session.active().unwrap().doc.slides.iter().map(|s| s.shapes[0].descr.clone()).collect()
}

#[test]
fn alt_texts_with_the_same_number_on_two_slides_are_two_undo_steps() {
    let mut h = alt_text_on_both_slides(0);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(alts(&h), ["Sun", ""]);
}

#[test]
fn undo_in_the_alt_text_stays_with_its_slide() {
    let mut h = alt_text_on_both_slides(30);
    for _ in 0..6 {
        key(&mut h, Key::Z, Modifiers::COMMAND, false);
        h.run_steps(2);
        let now = alts(&h);
        assert!("Moon".starts_with(&now[1]), "the second slide's object reads {:?}", now[1]);
    }
}

/// The first slide's text boxes (the title too) as the presentation has them.
fn bodies(h: &Harness) -> Vec<deckcraft_model::text::TextBody> {
    h.state().session.active().unwrap().doc.slides[0]
        .shapes
        .iter()
        .filter(|x| !x.ph_type().is_some_and(|k| k.is_footer_kind()))
        .filter_map(|x| x.text.clone())
        .filter(|b| !b.is_empty())
        .collect()
}

/// The outline of one slide with one title and one text box, made of these.
fn outline_of(title: deckcraft_model::text::TextBody, text: deckcraft_model::text::TextBody) -> Harness {
    let (mut h, _) = deck(1);
    h.state_mut().run("insert.textBox", json!({"rect": [100, 300, 600, 60], "text": "text"})).unwrap();
    h.state_mut().run("text.exit", json!({})).unwrap();
    let st = h.state_mut().session.active_mut().unwrap();
    let slide = std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut st.doc).slides[0]);
    slide.shapes.iter_mut().find(|x| x.ph_type().is_some_and(|k| k.is_title())).unwrap().text = Some(title);
    slide.shapes.iter_mut().find(|x| x.text.as_ref().is_some_and(|b| b.text() == "text")).unwrap().text = Some(text);
    h.state_mut().run("view.outline", json!({})).unwrap();
    h.run_steps(2);
    h
}

fn into_field(h: &mut Harness, words: &str) {
    use egui_kittest::kittest::Queryable as _;
    h.get_by(|n| {
        matches!(n.role(), egui::accesskit::Role::TextInput | egui::accesskit::Role::MultilineTextInput) && n.value().as_deref() == Some(words)
    })
    .focus();
    h.run_steps(2);
}

fn bold() -> deckcraft_model::text::RunProps {
    deckcraft_model::text::RunProps { bold: Some(true), ..Default::default() }
}

/// "Price now lower" with "now" bold and "lower" a link.
fn dressed() -> deckcraft_model::text::TextBody {
    use deckcraft_model::text::{Action, Hyperlink, Paragraph, Run, RunProps, TextBody};
    let link = Hyperlink {
        action: Action::Url { url: "https://example.org".into() },
        tooltip: String::new(),
        highlight_click: false,
        sound: None,
        stop_sound: false,
        zoom_return: None,
    };
    let runs =
        vec![Run::new("Price "), Run::with("now", bold()), Run::new(" "), Run::with("lower", RunProps { link: Some(link), ..Default::default() })];
    TextBody { paragraphs: vec![Paragraph { runs, ..Default::default() }], ..Default::default() }
}

/// A letter typed in the outline and taken back leaves everything as it was: a bold word, a link.
#[test]
fn a_letter_taken_back_in_the_outline_leaves_the_looks() {
    use deckcraft_model::text::TextBody;
    for in_title in [false, true] {
        let mut h = if in_title { outline_of(dressed(), TextBody::from_text("Other")) } else { outline_of(TextBody::from_text("Other"), dressed()) };
        let before = bodies(&h);
        into_field(&mut h, "Price now lower");
        key(&mut h, Key::Home, Modifiers::NONE, false);
        letters(&mut h, "x");
        let typed = bodies(&h);
        assert_eq!(typed[usize::from(!in_title)].text(), "xPrice now lower");
        assert_eq!(
            typed[usize::from(!in_title)].paragraphs[0].runs[1..],
            before[usize::from(!in_title)].paragraphs[0].runs[1..],
            "in title: {in_title}"
        );
        key(&mut h, Key::Backspace, Modifiers::NONE, false);
        h.run_steps(2);
        assert_eq!(bodies(&h), before, "in title: {in_title}");
    }
}

/// The outline shows a title's line break as a space: typing beside it keeps the break.
#[test]
fn a_title_of_two_lines_stays_so_when_typed_in_the_outline() {
    use deckcraft_model::text::{Paragraph, Run, RunKind, TextBody};
    let line = Run { text: String::new(), kind: RunKind::Break, props: Default::default() };
    let runs = vec![Run::new("Two"), line, Run::with("lines", bold())];
    let title = TextBody { paragraphs: vec![Paragraph { runs, ..Default::default() }], ..Default::default() };
    let mut h = outline_of(title, TextBody::from_text("Other"));
    into_field(&mut h, "Two lines");
    for (press, reads) in [(Key::Home, "xTwo\u{b}lines"), (Key::End, "xTwo\u{b}linesx")] {
        key(&mut h, press, Modifiers::NONE, false);
        letters(&mut h, "x");
        assert_eq!(bodies(&h)[0].text(), reads);
    }
    assert_eq!(bodies(&h)[0].paragraphs[0].runs.last().unwrap().props, bold());
}

/// Two lines joined and split again: the lines below keep their bullets, levels and looks.
#[test]
fn lines_joined_and_split_in_the_outline_leave_those_below() {
    use deckcraft_model::text::{Bullet, ParaProps, Paragraph, Run, TextBody};
    let line = |words: &str, level: u8, bullet: &str| Paragraph {
        level,
        props: ParaProps { bullet: Some(Bullet::Char { char: bullet.into() }), ..Default::default() },
        runs: vec![Run::with(words, bold())],
        ..Default::default()
    };
    let text =
        TextBody { paragraphs: vec![line("one", 0, "a"), line("two", 0, "a"), line("three", 1, "c"), line("four", 2, "d")], ..Default::default() };
    let mut h = outline_of(TextBody::from_text("Other"), text);
    let before = bodies(&h);
    into_field(&mut h, "one\ntwo\n\tthree\n\t\tfour");
    for _ in 0..4 {
        key(&mut h, Key::ArrowUp, Modifiers::NONE, false);
    }
    key(&mut h, Key::End, Modifiers::NONE, false);
    key(&mut h, Key::Delete, Modifiers::NONE, false);
    let joined = bodies(&h);
    assert_eq!(joined[1].text(), "onetwo\nthree\nfour");
    assert_eq!(joined[1].paragraphs[1..], before[1].paragraphs[2..], "joined");
    key(&mut h, Key::Enter, Modifiers::NONE, false);
    h.run_steps(2);
    let seen = |b: &TextBody| b.paragraphs.iter().map(|p| (p.level, p.props.clone(), p.runs.clone())).collect::<Vec<_>>();
    assert_eq!(seen(&bodies(&h)[1]), seen(&before[1]), "split again");
}

/// The wheel over the slide shows another slide while somebody types in the outline: the words
/// still go to their own slide, which is shown again.
#[test]
fn the_outline_types_on_its_own_slide_after_the_wheel() {
    let mut h = two_slides_from_a_file();
    h.state_mut().run("view.outline", json!({})).unwrap();
    h.run_steps(2);
    into_field(&mut h, "One");
    key(&mut h, Key::End, Modifiers::NONE, false);
    letters(&mut h, "x");
    let over = h.state().slide_rect.unwrap().center();
    h.event(Event::PointerMoved(over));
    h.run_steps(1);
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, -3.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    });
    h.run_steps(10);
    assert_eq!(h.state().session.active().unwrap().selection.slide, 1, "the wheel shows the second slide");
    letters(&mut h, "y");
    assert_eq!(titles(&h), ["Onexy", "Two"]);
    assert_eq!(h.state().session.active().unwrap().selection.slide, 0, "what is typed is in sight");
}

/// The box shows the first picked object's words, so they go to that one, not to all.
#[test]
fn alt_text_goes_to_the_object_it_is_shown_for() {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    let (mut h, _) = deck(1);
    rect(&mut h);
    rect(&mut h);
    let ids: Vec<u32> = h.state().session.active().unwrap().shapes().iter().rev().take(2).map(|x| x.id.0).collect();
    for (id, words) in ids.iter().zip(["Sun", "Moon"]) {
        h.state_mut().run("shape.altText", json!({"ids": [id], "text": words})).unwrap();
    }
    h.state_mut().ui.pane = Some("format".into());
    h.state_mut().ui.format_tab = "size".into();
    h.state_mut().run("edit.select", json!({"ids": ids})).unwrap();
    h.run_steps(2);
    let shown =
        h.get_by(|n| n.role() == egui::accesskit::Role::MultilineTextInput && ["Sun", "Moon"].contains(&n.value().unwrap_or_default().as_str()));
    let words = shown.accesskit_node().value().unwrap();
    shown.focus();
    h.run_steps(2);
    key(&mut h, Key::End, Modifiers::NONE, false);
    letters(&mut h, "x");
    let mut now: Vec<String> = h.state().session.active().unwrap().shapes().iter().rev().take(2).map(|x| x.descr.clone()).collect();
    let mut want: Vec<String> = ["Sun", "Moon"].map(|w| if w == words { format!("{w}x") } else { w.to_string() }).into();
    now.sort();
    want.sort();
    assert_eq!(now, want);
}

/// A new line is like the one above it, without its link; a line taken out whole takes nothing from
/// the others, though they begin with the same letter; a tab in front sets the level.
#[test]
fn whole_lines_come_and_go_in_the_outline() {
    use deckcraft_model::text::{Bullet, ParaProps, Paragraph, TextBody};
    let mut text = TextBody::from_text("one\ntwo\nthree");
    for (p, (level, bullet)) in text.paragraphs.iter_mut().zip([(0, "a"), (1, "b"), (2, "c")]) {
        (p.level, p.props) = (level, ParaProps { bullet: Some(Bullet::Char { char: bullet.into() }), ..Default::default() });
    }
    text.paragraphs[1].runs = dressed().paragraphs[0].runs[3..].to_vec();
    let mut h = outline_of(TextBody::from_text("Other"), text);
    let before = bodies(&h)[1].paragraphs.clone();
    let id = h.state().session.active().unwrap().doc.slides[0]
        .shapes
        .iter()
        .find(|x| x.text.as_ref().is_some_and(|b| b.text().ends_with("three")))
        .unwrap()
        .id
        .0;
    let mut set = |text: &str| -> Vec<Paragraph> {
        h.state_mut().run("text.set", json!({"id": id, "text": text, "typed": true})).unwrap();
        bodies(&h)[1].paragraphs.clone()
    };
    let more = set("one\n\tlower\n\tnew\n\t\tthree");
    assert_eq!((&more[..2], &more[3]), (&before[..2], &before[2]));
    assert_eq!((more[2].text().as_str(), more[2].level, &more[2].props), ("new", 1, &before[1].props));
    assert!(before[1].runs[0].props.link.is_some() && more[2].runs[0].props.link.is_none());
    assert_eq!(set("one\n\t\tthree"), [before[0].clone(), before[2].clone()]);
    let deeper = set("one\n\t\t\tthree");
    assert_eq!((deeper[1].level, deeper[1].text().as_str(), &deeper[1].props), (3, "three", &before[2].props));
}

/// "Agenda " and a bold date the file keeps as a field.
fn dated() -> deckcraft_model::text::TextBody {
    use deckcraft_model::text::{Paragraph, Run, RunKind, TextBody};
    let date = Run { text: "March 3, 2025".into(), props: bold(), kind: RunKind::Field { field: "datetime".into() } };
    TextBody { paragraphs: vec![Paragraph { runs: vec![Run::new("Agenda "), date], ..Default::default() }], ..Default::default() }
}

/// Types in the box that has the keyboard and reads [`dated`]: another day, then all up to the day
/// taken out. `now` reads the presentation.
fn change_the_date(h: &mut Harness, now: impl Fn(&Harness) -> deckcraft_model::text::TextBody) {
    use deckcraft_model::text::Run;
    key(h, Key::Home, Modifiers::NONE, false);
    for _ in 0.."Agenda March 3".len() {
        key(h, Key::ArrowRight, Modifiers::NONE, false);
    }
    key(h, Key::Backspace, Modifiers::NONE, false);
    assert_eq!(now(h).text(), "Agenda March , 2025");
    letters(h, "4");
    assert_eq!(now(h).paragraphs[0].runs, [Run::new("Agenda "), Run::with("March 4, 2025", bold())]);
}

fn cut_into_the_date(h: &mut Harness, now: impl Fn(&Harness) -> deckcraft_model::text::TextBody) {
    use deckcraft_model::text::Run;
    key(h, Key::Home, Modifiers::NONE, false);
    for _ in 0.."Agenda March ".len() {
        key(h, Key::ArrowRight, Modifiers::SHIFT, false);
    }
    key(h, Key::Delete, Modifiers::NONE, false);
    assert_eq!(now(h).paragraphs[0].runs, [Run::with("3, 2025", bold())]);
}

/// A date, slide number or equation reads as letters in the outline and in the notes: what is typed
/// in it is what the presentation gets.
#[test]
fn a_letter_replaced_inside_a_date_in_the_outline() {
    let mut h = outline_of(deckcraft_model::text::TextBody::from_text("Other"), dated());
    into_field(&mut h, "Agenda March 3, 2025");
    change_the_date(&mut h, |h| bodies(h)[1].clone());
}

#[test]
fn a_selection_that_ends_inside_a_date_in_the_outline() {
    let mut h = outline_of(deckcraft_model::text::TextBody::from_text("Other"), dated());
    into_field(&mut h, "Agenda March 3, 2025");
    cut_into_the_date(&mut h, |h| bodies(h)[1].clone());
}

fn dated_notes() -> Harness {
    let (mut h, _) = deck(1);
    h.state_mut().run("slide.notes", json!({"index": 0, "body": dated()})).unwrap();
    h.run_steps(2);
    write(&mut h);
    h
}

fn first_notes(h: &Harness) -> deckcraft_model::text::TextBody {
    h.state().session.active().unwrap().doc.slides[0].notes.clone()
}

#[test]
fn a_letter_replaced_inside_a_date_in_the_notes() {
    change_the_date(&mut dated_notes(), first_notes);
}

#[test]
fn a_selection_that_ends_inside_a_date_in_the_notes() {
    cut_into_the_date(&mut dated_notes(), first_notes);
}

/// The Alt Text window shows the first picked object's words: they go to that one. The mark
/// "decorative" goes to all, in the same undo step, and takes no words away.
#[test]
fn the_alt_text_window_leaves_the_other_objects_words() {
    use egui_kittest::kittest::Queryable as _;
    let (mut h, _) = deck(1);
    rect(&mut h);
    rect(&mut h);
    let ids: Vec<u32> = h.state().session.active().unwrap().shapes().iter().rev().take(2).map(|x| x.id.0).collect();
    for (id, words) in ids.iter().zip(["Sun", "Moon"]) {
        h.state_mut().run("shape.altText", json!({"ids": [id], "text": words})).unwrap();
    }
    h.state_mut().run("edit.select", json!({"ids": ids})).unwrap();
    let now = |h: &Harness| -> Vec<(String, bool)> {
        h.state().session.active().unwrap().shapes().iter().rev().take(2).map(|x| (x.descr.clone(), x.decorative)).collect()
    };
    for decorative in [false, true] {
        h.state_mut().run("app.dialog", json!({"id": "altText"})).unwrap();
        h.run_steps(3);
        if decorative {
            h.get_by_label("Mark as decorative").click();
            h.run_steps(2);
        }
        let before = steps(&h);
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert_eq!(now(&h), [("Sun".to_string(), decorative), ("Moon".to_string(), decorative)]);
        assert!(steps(&h) <= before + 1, "one undo step");
    }
}

/// Ctrl+X held down sends one Cut after the other: it takes one slide, and that one stays to be pasted.
#[test]
fn cut_held_in_the_list_takes_one_slide() {
    let (mut h, _) = deck(5);
    let p = in_list(&h);
    click(&mut h, p);
    let first = h.state().session.active().unwrap().doc.slides[0].id;
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    for _ in 0..4 {
        h.event(Event::Cut);
        h.run_steps(1);
    }
    assert_eq!(count(&h), 4, "the key held down takes no more");
    assert_eq!(h.state().session.clipboard.slides.iter().map(|s| s.id).collect::<Vec<_>>(), [first]);
    // X let go and pressed again, Ctrl still down.
    h.event(Event::Key { key: Key::X, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::COMMAND });
    h.run_steps(1);
    h.event(Event::Cut);
    h.run_steps(1);
    assert_eq!(count(&h), 3, "pressed again, it takes the next");
    // A browser may keep the release of X to itself: letting go of Ctrl counts too.
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(1);
    h.event(Event::ModifiersChanged(Modifiers::COMMAND));
    h.event(Event::Cut);
    h.run_steps(1);
    assert_eq!(count(&h), 2);
}

/// Keys that arrive together are taken one after the other: the object picked by the first one leaves the list.
#[test]
fn keys_that_arrive_together_leave_the_list_too() {
    let (mut h, _) = deck(3);
    h.state_mut().run("edit.selectAll", json!({})).unwrap();
    h.state_mut().run("edit.delete", json!({})).unwrap();
    rect(&mut h);
    let p = in_list(&h);
    click(&mut h, p);
    assert_eq!(shapes(&h), 1);
    let press = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    h.input_mut().events.extend([Key::Tab, Key::Backspace, Key::Delete].map(press));
    h.run_steps(2);
    assert_eq!(shapes(&h), 0, "Tab picked the rectangle, Backspace took it");
    assert_eq!(count(&h), 3, "Delete had nothing left to take");
}

/// Which slides are picked in the list, by their place.
fn picked(h: &Harness) -> Vec<usize> {
    let d = h.state().session.active().unwrap();
    let mut at: Vec<usize> = d.selection.slides.iter().filter_map(|id| d.doc.slide_index(*id)).collect();
    at.sort_unstable();
    at
}

/// egui takes a key for held down until it sees the release.
fn let_go(h: &mut Harness, key: Key) {
    h.event(Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

/// Backspace is Delete there too: every slide picked goes, and held down it takes no more.
#[test]
fn backspace_in_the_list_takes_the_slides_picked() {
    let (mut h, _) = deck(5);
    let p = in_list(&h);
    click(&mut h, p);
    h.state_mut().run("slide.selectSlides", json!({"indices": [0, 1]})).unwrap();
    key(&mut h, Key::Backspace, Modifiers::NONE, false);
    assert_eq!(count(&h), 3);
    key(&mut h, Key::Backspace, Modifiers::NONE, true);
    assert_eq!(count(&h), 3, "held down");
}

/// Ctrl+D copies the slides picked in the list, and still the object picked on the slide.
#[test]
fn ctrl_d_in_the_list_copies_the_slides_picked() {
    let (mut h, _) = deck(4);
    let p = in_list(&h);
    click(&mut h, p);
    key(&mut h, Key::D, Modifiers::COMMAND, false);
    let_go(&mut h, Key::D);
    assert_eq!(count(&h), 5);
    h.state_mut().run("slide.selectSlides", json!({"indices": [0, 1]})).unwrap();
    key(&mut h, Key::D, Modifiers::COMMAND, false);
    assert_eq!(count(&h), 7);
    key(&mut h, Key::D, Modifiers::COMMAND, true);
    assert_eq!(count(&h), 7, "held down");
    let_go(&mut h, Key::D);
    rect(&mut h);
    let had = shapes(&h);
    key(&mut h, Key::D, Modifiers::COMMAND, false);
    assert_eq!((count(&h), shapes(&h)), (7, had + 1));
}

/// Shift with an arrow picks one slide more, or one less on the way back, and stops at the ends.
#[test]
fn shift_and_an_arrow_pick_more_slides() {
    let (mut h, _) = deck(4);
    let p = in_list(&h);
    click(&mut h, p);
    for (arrow, want) in [
        (Key::ArrowUp, vec![0]),
        (Key::ArrowDown, vec![0, 1]),
        (Key::ArrowDown, vec![0, 1, 2]),
        (Key::ArrowUp, vec![0, 1]),
        (Key::ArrowDown, vec![0, 1, 2]),
        (Key::ArrowDown, vec![0, 1, 2, 3]),
        (Key::ArrowDown, vec![0, 1, 2, 3]),
        (Key::ArrowUp, vec![0, 1, 2]),
    ] {
        key(&mut h, arrow, Modifiers::SHIFT, false);
        assert_eq!(picked(&h), want, "{arrow:?}");
    }
    delete(&mut h);
    assert_eq!(count(&h), 1);
}

/// A show starts on a slide, and the keys stay with that slide when it ends; so too when a double click in the
/// list started it.
#[test]
fn after_a_show_the_keys_belong_to_the_slide() {
    for twice in [false, true] {
        let (mut h, _) = deck(4);
        let p = in_list(&h);
        click(&mut h, p);
        if twice {
            click(&mut h, p);
        } else {
            h.state_mut().run("show.start", json!({"from": 0})).unwrap();
        }
        h.run_steps(2);
        assert!(h.state().show.is_some(), "a double click: {twice}");
        h.state_mut().run("show.end", json!({})).unwrap();
        h.run_steps(2);
        delete(&mut h);
        key(&mut h, Key::Backspace, Modifiers::NONE, false);
        h.event(Event::Cut);
        h.run_steps(2);
        assert_eq!(count(&h), 4, "a double click: {twice}");
        click(&mut h, p);
        delete(&mut h);
        assert_eq!(count(&h), 3, "a click in the list goes back to it, a double click: {twice}");
    }
}

/// Whatever was done on the slide, with several slides still chosen in the list or not: no slide goes.
#[test]
fn no_key_on_the_slide_takes_a_slide() {
    type Before = fn(&mut Harness);
    let before: [(&str, Before); 5] = [
        ("several slides chosen", |h| {
            h.state_mut().run("slide.selectSlides", json!({"indices": [0, 1]})).unwrap();
        }),
        ("undo", |h| {
            rect(h);
            key(h, Key::Z, Modifiers::COMMAND, false);
        }),
        ("another slide", |h| key(h, Key::PageDown, Modifiers::NONE, false)),
        ("a new slide", |h| {
            h.state_mut().run("slide.new", json!({})).unwrap();
        }),
        ("words typed", |h| {
            h.state_mut().run("insert.textBox", json!({"rect": [100, 300, 300, 40], "text": "words"})).unwrap();
            h.state_mut().run("text.edit", json!({})).unwrap();
            h.run_steps(2);
            for _ in 0..3 {
                key(h, Key::Escape, Modifiers::NONE, false);
            }
        }),
    ];
    for (what, act) in before {
        let (mut h, _) = deck(4);
        let p = in_list(&h);
        click(&mut h, p);
        let p = beside_slide(&h);
        click(&mut h, p);
        act(&mut h);
        h.run_steps(2);
        let had = count(&h);
        for _ in 0..3 {
            delete(&mut h);
            key(&mut h, Key::Backspace, Modifiers::NONE, false);
            h.event(Event::Cut);
            h.run_steps(2);
        }
        assert_eq!(count(&h), had, "{what}");
    }
}

#[test]
fn no_slide_goes_during_a_show() {
    let (mut h, _) = deck(3);
    let p = in_list(&h);
    click(&mut h, p);
    h.state_mut().run("show.start", json!({"from": 0})).unwrap();
    h.run_steps(2);
    assert!(h.state().show.is_some());
    delete(&mut h);
    h.event(Event::Cut);
    h.run_steps(2);
    assert_eq!(count(&h), 3);
}

/// A tap can press and let go within one frame: the double click that starts a show still leaves the list.
#[test]
fn a_double_click_within_one_frame_leaves_the_list_too() {
    let (mut h, _) = deck(4);
    let p = in_list(&h);
    click(&mut h, p);
    let button = |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.input_mut().events.extend([button(true), button(false)]);
    h.run_steps(2);
    assert!(h.state().show.is_some(), "it started the show");
    h.state_mut().run("show.end", json!({})).unwrap();
    h.run_steps(2);
    delete(&mut h);
    assert_eq!(count(&h), 4);
}

/// Under an open menu the slides stay as they are.
#[test]
fn no_key_changes_the_slides_under_an_open_menu() {
    let (mut h, _) = deck(4);
    let p = in_list(&h);
    click(&mut h, p);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: p, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
    let keys = [(Key::Delete, Modifiers::NONE), (Key::Backspace, Modifiers::NONE), (Key::D, Modifiers::COMMAND), (Key::ArrowDown, Modifiers::SHIFT)];
    for (k, modifiers) in keys {
        assert!(egui::Popup::is_any_open(&h.ctx), "the menu is open, before {k:?}");
        key(&mut h, k, modifiers, false);
        let_go(&mut h, k);
        assert_eq!((count(&h), picked(&h)), (4, vec![0]), "{k:?}");
    }
    assert!(egui::Popup::is_any_open(&h.ctx), "the menu is open, before Ctrl+X");
    h.event(Event::Cut);
    h.run_steps(2);
    assert_eq!(count(&h), 4, "Ctrl+X");
    key(&mut h, Key::Escape, Modifiers::NONE, false);
    h.run_steps(2);
    assert!(!egui::Popup::is_any_open(&h.ctx));
    click(&mut h, p);
    delete(&mut h);
    assert_eq!(count(&h), 3, "the menu is gone");
}

/// A key that arrives together with the one that starts the show takes no slide from under it.
#[test]
fn a_key_together_with_the_start_of_a_show_takes_no_slide() {
    let press = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    for view in [ViewMode::Normal, ViewMode::Sorter] {
        for next in [press(Key::Delete), press(Key::Backspace), Event::Cut] {
            let (mut h, _) = deck(3);
            let p = in_list(&h);
            click(&mut h, p);
            h.state_mut().ui.view = view;
            h.run_steps(2);
            h.input_mut().events.extend([press(Key::F5), next.clone()]);
            h.run_steps(2);
            assert!(h.state().show.is_some());
            assert_eq!(count(&h), 3, "{view:?}, {next:?}");
        }
    }
}

/// Edit > Duplicate says Ctrl+D and does what Ctrl+D does: slides in the list, the object on the slide.
#[test]
fn duplicate_from_the_menu_copies_what_ctrl_d_copies() {
    let (mut h, _) = deck(3);
    let p = beside_slide(&h);
    click(&mut h, p);
    assert!(!crate::ribbon::enabled(h.state(), "edit.duplicate"), "nothing to copy");
    let p = in_list(&h);
    click(&mut h, p);
    assert!(crate::ribbon::enabled(h.state(), "edit.duplicate"), "a slide to copy");
    h.state_mut().run("edit.duplicate", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!((count(&h), picked(&h)), (4, vec![1]));
    rect(&mut h);
    let had = shapes(&h);
    h.state_mut().run("edit.duplicate", json!({})).unwrap();
    assert_eq!((count(&h), shapes(&h)), (4, had + 1));
}

/// Shift with an arrow that points out of the deck leaves the slides picked as they are.
#[test]
fn shift_and_an_arrow_at_the_end_keep_what_is_picked() {
    let (mut h, _) = deck(4);
    let p = in_list(&h);
    click(&mut h, p);
    for (indices, arrow) in [([3, 0], Key::ArrowUp), ([0, 3], Key::ArrowDown)] {
        h.state_mut().run("slide.selectSlides", json!({"indices": indices})).unwrap();
        key(&mut h, arrow, Modifiers::SHIFT, false);
        assert_eq!(picked(&h), [0, 3], "{arrow:?}");
    }
}

//! The add-word hook (own process: the hook is set once for the whole program).
use deckcraft_engine::spell;
use std::sync::Mutex;

static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[test]
fn add_goes_to_the_hook_not_a_file() {
    spell::set_add_hook(|w| SEEN.lock().unwrap().push(w.to_string()));
    spell::set_user_words(["wrld".to_string()]);
    spell::add_user_word(" teh ").unwrap();
    spell::add_user_word("teh").unwrap(); // already there: the hook is not called twice
    assert_eq!(*SEEN.lock().unwrap(), vec!["teh".to_string()]);
    assert_eq!(spell::user_words(), vec!["teh".to_string(), "wrld".to_string()]);
}

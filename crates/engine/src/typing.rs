//! Text typed in a box beside the slide (speaker notes, the outline) is written to the presentation
//! letter by letter, so what is saved, printed or shown never misses it. A stretch of typing stays
//! one undo step and one journal record.

use std::sync::Arc;

use deckcraft_model::Presentation;
use serde_json::Value;

use crate::{Result, Session};

/// The last thing typed: the command, the box, and the presentation as it was right after it.
#[derive(Clone, Debug)]
pub struct Typed {
    id: String,
    field: u64,
    after: Arc<Presentation>,
}

impl Session {
    /// Run `id` for a letter typed in the box `field` stands for. It joins the step of the letters
    /// before it, unless `new_step` says the person paused or anything else changed since.
    pub fn execute_typed(&mut self, id: &str, params: &Value, field: u64, new_step: bool) -> Result<Value> {
        let goes_on = !new_step
            && self.active().is_some_and(|st| {
                st.history.redo.is_empty() && st.typed.as_ref().is_some_and(|t| t.id == id && t.field == field && Arc::ptr_eq(&t.after, &st.doc))
            });
        let r = if goes_on {
            self.settle_composition();
            // As a part of the step before: no undo step or record of its own.
            self.depth += 1;
            let r = self.execute(id, params);
            self.depth -= 1;
            if r.is_ok()
                && let Some(last) = self.journal.last_mut().filter(|(last, _)| last == id)
            {
                last.1 = params.clone();
            }
            r?
        } else {
            self.execute(id, params)?
        };
        if let Some(st) = self.active_mut() {
            st.typed = Some(Typed { id: id.to_string(), field, after: st.doc.clone() });
        }
        Ok(r)
    }
}

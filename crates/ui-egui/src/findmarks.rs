//! Words marked by a Find bar the host app draws around the editor (Starbase Slides). The host
//! says which words, this paints them over the slide and in the notes, and scrolls to the one shown.

use deckcraft_engine::{DocState, Target, TextSel};
use deckcraft_geom::{Affine, Point};
use deckcraft_model::{ShapeId, SlideId};
use egui::{Color32, Pos2, Rect, Stroke, pos2, vec2};

use crate::SlideApp;

/// One found piece of text, as `text.find` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindMark {
    pub slide: SlideId,
    /// `None`: in the speaker notes.
    pub shape: Option<ShapeId>,
    pub cell: Option<(usize, usize)>,
    pub para: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, Default)]
pub struct FindMarks {
    /// The document the marks belong to; in another one nothing is painted.
    pub uid: u64,
    pub marks: Vec<FindMark>,
    /// The one being looked at, an index into `marks`.
    pub shown: Option<usize>,
    /// Scroll the shown one into view; cleared once that is done.
    pub reveal: bool,
    /// Where the marks were last painted: index into `marks` and screen rect.
    pub on_slide: Vec<(usize, Rect)>,
    pub in_notes: Vec<(usize, Rect)>,
}

type Laid = (deckcraft_text::TextLayout, Affine);

/// Fill and edge. `dark` is the page under the mark, not the app's theme alone.
fn look(dark: bool, shown: bool) -> (Color32, Stroke) {
    let c = |r, g, b, a| Color32::from_rgba_unmultiplied(r, g, b, a);
    match (dark, shown) {
        (false, false) => (c(0xFF, 0xE0, 0x3D, 0x90), Stroke::NONE),
        (true, false) => (c(0xC8, 0xA8, 0x00, 0x70), Stroke::NONE),
        (false, true) => (c(0xFF, 0x7A, 0x00, 0x73), Stroke::new(1.5, Color32::from_rgb(0xB3, 0x5C, 0x00))),
        (true, true) => (c(0xFF, 0x7A, 0x00, 0x73), Stroke::new(1.5, Color32::from_rgb(0xFF, 0xB3, 0x4D))),
    }
}

/// The marks on the slide being shown, in slide points: each text is laid out once.
pub(crate) fn quads(app: &SlideApp) -> Vec<(usize, Vec<[Point; 4]>)> {
    let m = &app.find_marks;
    let Some(st) = app.session.active().filter(|st| st.uid == m.uid && st.selection.target == Target::Slides) else { return vec![] };
    let Some(slide) = st.current_slide().map(|s| s.id) else { return vec![] };
    let mut laid: Option<(ShapeId, Option<(usize, usize)>, Option<Laid>)> = None;
    let mut out = vec![];
    for (i, k) in m.marks.iter().enumerate().filter(|(_, k)| k.slide == slide) {
        let Some(shape) = k.shape else { continue };
        if laid.as_ref().is_none_or(|(s, c, _)| (*s, *c) != (shape, k.cell)) {
            laid = Some((shape, k.cell, frame(st, shape, k.cell)));
        }
        let Some((_, _, Some((l, to_slide)))) = &laid else { continue };
        let at = |ch| deckcraft_text::Pos { para: k.para, ch };
        let rects = l.selection_rects(at(k.start), at(k.end));
        let q: Vec<[Point; 4]> = rects
            .into_iter()
            .map(|r| [Point::new(r.x0, r.y0), Point::new(r.x1, r.y0), Point::new(r.x1, r.y1), Point::new(r.x0, r.y1)].map(|p| *to_slide * p))
            .collect();
        if !q.is_empty() {
            out.push((i, q));
        }
    }
    out
}

fn frame(st: &DocState, shape: ShapeId, cell: Option<(usize, usize)>) -> Option<Laid> {
    deckcraft_engine::cmd::text::text_frame(st, &TextSel { shape, cell, ..TextSel::default() })
}

/// The scroll offset at which the shown mark is on screen, when it was asked for. `content` is the
/// slide's rect unscrolled.
pub(crate) fn reveal(app: &mut SlideApp, quads: &[(usize, Vec<[Point; 4]>)], content: Rect, scale: f32, avail: Rect, offset: egui::Vec2) -> egui::Vec2 {
    let m = &mut app.find_marks;
    let Some(shown) = m.shown.filter(|i| m.reveal && m.marks.get(*i).is_some_and(|k| k.shape.is_some())) else { return offset };
    m.reveal = false;
    let Some((_, q)) = quads.iter().find(|(i, _)| *i == shown) else { return offset };
    let points = q.iter().flatten().map(|p| pos2(content.min.x + p.x as f32 * scale, content.min.y + p.y as f32 * scale));
    let r = points.fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(p, p)));
    let pad = vec2(40.0, 40.0).min(avail.size() / 4.0);
    let mut o = offset;
    for a in 0..2 {
        o[a] = o[a].max(r.max[a] - avail.max[a] + pad[a]).min(r.min[a] - avail.min[a] - pad[a]);
    }
    o
}

/// Paints the marks over the slide.
pub(crate) fn paint(app: &mut SlideApp, painter: &egui::Painter, quads: &[(usize, Vec<[Point; 4]>)], to_screen: impl Fn(Point) -> Pos2) {
    let m = &mut app.find_marks;
    m.on_slide.clear();
    for (i, q) in quads {
        let (fill, edge) = look(false, m.shown == Some(*i));
        for pts in q {
            let pts: Vec<Pos2> = pts.iter().map(|p| to_screen(*p)).collect();
            m.on_slide.push((*i, Rect::from_points(&pts)));
            painter.add(egui::Shape::convex_polygon(pts, fill, edge));
        }
    }
}

/// Paints the marks in the notes of the slide being shown, over the notes editor's own text, and
/// scrolls there when the shown one was asked for.
pub(crate) fn paint_notes(app: &mut SlideApp, ui: &egui::Ui, body: &deckcraft_model::TextBody, galley: &egui::Galley, at: Pos2, dark: bool) {
    let Some((uid, slide)) = app.session.active().and_then(|st| Some((st.uid, st.current_slide()?.id))) else { return };
    let m = &mut app.find_marks;
    m.in_notes.clear();
    if m.uid != uid {
        return;
    }
    // The editor holds the paragraphs one after the other with a line break between.
    let mut begins = vec![0];
    for p in &body.paragraphs {
        begins.push(begins.last().copied().unwrap_or(0) + p.char_len() + 1);
    }
    for (i, k) in m.marks.iter().enumerate().filter(|(_, k)| k.slide == slide && k.shape.is_none()) {
        let Some(from) = body.paragraphs.get(k.para).and(begins.get(k.para)) else { continue };
        let shown = m.shown == Some(i);
        let (fill, edge) = look(dark, shown);
        for r in rows(galley, from + k.start, from + k.end) {
            let r = r.translate(at.to_vec2());
            ui.painter().rect(r, 0.0, fill, edge, egui::StrokeKind::Inside);
            m.in_notes.push((i, r));
            if shown && m.reveal {
                m.reveal = false;
                ui.scroll_to_rect(r.expand(4.0), None);
            }
        }
    }
}

/// Characters `a..b` of the galley as one rect per row.
fn rows(galley: &egui::Galley, a: usize, b: usize) -> Vec<Rect> {
    let at = |i: usize| galley.pos_from_cursor(egui::text::CCursor::new(i));
    let mut out: Vec<Rect> = vec![];
    for i in a..b {
        let (l, r) = (at(i), at(i + 1));
        // The last character of a wrapped row ends at the row's edge, not where the next one begins.
        let right = if (l.top() - r.top()).abs() < 1.0 { r.left() } else { l.left() + l.height() * 0.4 };
        let one = Rect::from_min_max(pos2(l.left().min(right), l.top()), pos2(l.left().max(right), l.bottom()));
        match out.last_mut().filter(|o| (o.top() - one.top()).abs() < 1.0) {
            Some(o) => *o = o.union(one),
            None => out.push(one),
        }
    }
    out
}

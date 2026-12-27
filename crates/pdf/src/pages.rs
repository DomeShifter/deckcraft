//! The pages an export makes, before anything is drawn. The PDF is written from this list and
//! [`page_image`] draws from it, so a preview and the paper cannot differ.

use deckcraft_model::text::{Align, BodyProps, Bullet, Paragraph, RunProps, Spacing, TextBody};
use deckcraft_model::{ColorRef, Fill, Master, Presentation, Rgba, Shape};
use deckcraft_render::{Image, PageArt, PlacedText, RenderOpts};
use deckcraft_text::TextLayout;
use kurbo::{Affine, Point, Rect};

use crate::{MAX_NOTE_LINES, PageLayout, PdfError, PdfOptions, Result, handout_boxes, notes_frames, notes_slide_box};

/// The line around a slide on a notes page or handout, and the ruled lines beside it.
pub(crate) const FRAME: (Rgba, f64) = (Rgba::rgb(0x80, 0x80, 0x80), 0.5);
pub(crate) const RULE: (Rgba, f64) = (Rgba::rgb(0xB0, 0xB0, 0xB0), 0.5);

const NOTES_SIZE: f64 = 12.0;
/// From one line of the notes to the next.
const NOTES_LINE: f64 = NOTES_SIZE * 1.3;
/// Notes narrower than this are not set in the notes master's frame.
const NOTES_MIN_WIDTH: f64 = 72.0;
/// Space above and below the notes on a page that holds nothing else.
const NOTES_MARGIN: f64 = 54.0;

/// One page of the export, in points from its top left corner.
pub struct Page {
    pub size: (f64, f64),
    /// Slide indices with their boxes. Empty on a page that only carries on with a slide's notes.
    pub slides: Vec<(usize, Rect)>,
    /// A thin line around each slide.
    pub framed: bool,
    /// Ruled lines to write on.
    pub rules: Vec<(Point, Point)>,
    /// Speaker notes, then header, date, footer and page number.
    pub texts: Vec<PlacedText>,
}

/// The slides `opts` asks for, in order.
fn chosen(pres: &Presentation, opts: &PdfOptions) -> Vec<usize> {
    match &opts.slides {
        Some(v) => v.iter().copied().filter(|i| *i < pres.slides.len()).collect(),
        None => (0..pres.slides.len()).filter(|i| opts.include_hidden || !pres.slides[*i].hidden).collect(),
    }
}

/// Every page of the export, in order. Notes too long for one page go on to as many as they need.
pub fn pages(pres: &Presentation, opts: &PdfOptions) -> Result<Vec<Page>> {
    let slides = chosen(pres, opts);
    if slides.is_empty() {
        return Err(PdfError::NoPages);
    }
    let (sw, sh) = (pres.slide_size.width.max(1.0), pres.slide_size.height.max(1.0));
    let paper = opts.paper;
    let texts = |master: Option<&Master>, n: usize| if opts.header_footer { page_texts(pres, master, paper, n) } else { Vec::new() };
    let mut out = Vec::new();
    match opts.layout {
        PageLayout::Slides => out.extend(slides.iter().map(|&i| Page {
            size: (sw, sh),
            slides: vec![(i, Rect::new(0.0, 0.0, sw, sh))],
            framed: false,
            rules: Vec::new(),
            texts: Vec::new(),
        })),
        PageLayout::Notes => {
            let (slide, mut area) = notes_frames(pres, paper);
            if area.width() < NOTES_MIN_WIDTH {
                let below = notes_slide_box(paper, sw / sh).y1.max(slide.y1) + 36.0;
                area = Rect::new(72.0, below, paper.0 - 72.0, paper.1 - NOTES_MARGIN);
            }
            for i in slides {
                let mut boxes = vec![(i, slide)];
                for notes in notes_by_page(&pres.slides[i].notes_text(), area, paper) {
                    let mut on_page: Vec<PlacedText> = notes.into_iter().collect();
                    on_page.extend(texts(pres.notes_master.as_deref(), i + 1));
                    out.push(Page { size: paper, slides: std::mem::take(&mut boxes), framed: opts.frame_slides, rules: Vec::new(), texts: on_page });
                }
            }
        }
        PageLayout::Handouts { per_page } => {
            let boxes = handout_boxes(per_page, paper, sw / sh);
            for (p, some) in slides.chunks(boxes.len()).enumerate() {
                let slides: Vec<_> = some.iter().zip(&boxes).map(|(i, b)| (*i, *b)).collect();
                let rules = if per_page == 3 {
                    slides.iter().flat_map(|(_, b)| ruled(Rect::new(b.x1 + 24.0, b.y0, paper.0 - 54.0, b.y1))).collect()
                } else {
                    Vec::new()
                };
                out.push(Page { size: paper, slides, framed: opts.frame_slides, rules, texts: texts(pres.handout_master.as_deref(), p + 1) });
            }
        }
    }
    Ok(out)
}

/// `page` as a picture, `scale` pixels to the point.
pub fn page_image(pres: &Presentation, page: &Page, scale: f64, opts: &RenderOpts) -> Image {
    let art =
        PageArt { size: page.size, slides: &page.slides, frame: page.framed.then_some(FRAME), rules: &page.rules, rule: RULE, texts: &page.texts };
    deckcraft_render::render_page(pres, &art, scale, opts)
}

/// Ruled lines for handwritten notes in `r`.
fn ruled(r: Rect) -> Vec<(Point, Point)> {
    // Counted, not stepped: at huge coordinates adding 22 leaves y unchanged, and a huge page
    // would want millions of rules.
    let first = r.y0 + 18.0;
    let count = ((r.y1 - first) / 22.0).floor() + 1.0;
    if count.is_nan() || count < 1.0 {
        return Vec::new();
    }
    (0..(count.min(MAX_NOTE_LINES as f64) as usize)).map(|i| first + 22.0 * i as f64).map(|y| (Point::new(r.x0, y), Point::new(r.x1, y))).collect()
}

/// Lays plain `text` out `width` wide by the text engine: other alphabets take the fonts they need,
/// a word longer than the line is broken, right-to-left text runs from the right.
fn plain(text: &str, width: f64, size: f64, grey: u8) -> (TextLayout, TextBody) {
    let run = RunProps {
        size: Some(size),
        font: Some(deckcraft_fonts::DEFAULT_FAMILY.into()),
        fill: Some(Fill::solid(ColorRef::rgb(Rgba::rgb(grey, grey, grey)))),
        ..Default::default()
    };
    let mut body = TextBody::from_text(&text.replace('\u{b}', "\n"));
    for p in &mut body.paragraphs {
        style(p, &run, size * 1.3);
        if deckcraft_model::bidi::first_strong_is_rtl(&p.text()) {
            (p.props.rtl, p.props.align) = (Some(true), Some(Align::Right));
        }
    }
    body.body = BodyProps { inset_l: Some(0.0), inset_t: Some(0.0), inset_r: Some(0.0), inset_b: Some(0.0), ..Default::default() };
    let shape = Shape { text_box: true, text: Some(body.clone()), ..Default::default() };
    let pres = Presentation::default();
    let master = Master::default();
    let ctx = deckcraft_model::resolve::Ctx::for_master(&pres, &master);
    let opts = deckcraft_text::Opts { rect: Rect::new(0.0, 0.0, width, 1.0), fields: &deckcraft_text::NoFields, prompt_color: None, no_shrink: true };
    (deckcraft_text::layout(&ctx, &shape, &body, &opts), body)
}

fn style(p: &mut Paragraph, run: &RunProps, line: f64) {
    for r in &mut p.runs {
        r.props = run.clone();
    }
    p.end_props = run.clone();
    p.props.line_spacing = Some(Spacing::Pts(line));
    p.props.space_before = Some(Spacing::Pts(0.0));
    p.props.space_after = Some(Spacing::Pts(0.0));
    p.props.bullet = Some(Bullet::None);
    p.props.margin_left = Some(0.0);
    p.props.indent = Some(0.0);
    p.props.align = Some(Align::Left);
}

/// The notes cut into pages: the first in `area`, the rest on pages of their own. There is always a
/// first page, and it may have no notes on it.
fn notes_by_page(text: &str, area: Rect, paper: (f64, f64)) -> Vec<Option<PlacedText>> {
    let text = text.trim_end();
    if text.is_empty() {
        return vec![None];
    }
    let (layout, body) = plain(text, area.width(), NOTES_SIZE, 0x20);
    let tops: Vec<f64> = layout.lines.iter().map(|l| l.top).collect();
    // The runs of each line, by where their baseline is: the notes are one column.
    let mut of_line: Vec<Vec<usize>> = vec![Vec::new(); tops.len()];
    for (r, run) in layout.runs.iter().enumerate() {
        let Some(g) = run.glyphs.first() else { continue };
        let line = tops.partition_point(|t| *t <= g.2).saturating_sub(1);
        if let Some(l) = of_line.get_mut(line) {
            l.push(r);
        }
    }
    let rows = |height: f64| (height / NOTES_LINE + 1e-6).floor().max(0.0) as usize;
    let (first, rest) = (rows(area.height()), rows(paper.1 - 2.0 * NOTES_MARGIN).max(1));
    let mut out = Vec::new();
    let mut at = 0;
    while at < tops.len() || out.is_empty() {
        let (top, room) = if out.is_empty() { (area.y0, first) } else { (NOTES_MARGIN, rest) };
        // A page of its own never starts with empty lines.
        while !out.is_empty() && of_line.get(at).is_some_and(Vec::is_empty) {
            at += 1;
        }
        let end = (at + room).min(tops.len());
        let lines = at..end;
        at = end;
        let runs: Vec<_> = lines.clone().flat_map(|l| of_line[l].iter().map(|r| layout.runs[*r].clone())).collect();
        if runs.is_empty() {
            if out.is_empty() {
                out.push(None);
            }
            continue;
        }
        // Only the paragraphs on this page keep their words.
        let mut kept = TextBody { paragraphs: vec![Paragraph::default(); body.paragraphs.len()], ..Default::default() };
        for p in layout.lines[lines.clone()].iter().map(|l| l.para) {
            if kept.paragraphs[p].runs.is_empty() {
                kept.paragraphs[p] = body.paragraphs[p].clone();
            }
        }
        let transform = Affine::translate((area.x0, top - tops[lines.start]));
        out.push(Some(PlacedText { layout: TextLayout { runs, inner: layout.inner, ..Default::default() }, transform, body: kept }));
    }
    out
}

/// A notes or handout page's header, date, footer and page number from its master; just the page
/// number when the deck has no such master.
fn page_texts(pres: &Presentation, master: Option<&Master>, (pw, ph): (f64, f64), n: usize) -> Vec<PlacedText> {
    let Some(m) = master else {
        let (layout, body) = plain(&n.to_string(), 60.0, 9.0, 0x60);
        let base = layout.lines.first().map_or(0.0, |l| l.baseline);
        return vec![PlacedText { layout, transform: Affine::translate((pw - 72.0, ph - 30.0 - base)), body }];
    };
    // Laid out by the text engine in the placeholders, scaled from the notes size to the page:
    // wrapping, alignment and mixed formatting as the master has them.
    let view = Affine::scale_non_uniform(pw / pres.notes_size.width.max(1.0), ph / pres.notes_size.height.max(1.0));
    let mut texts = deckcraft_render::place_master_texts(pres, m, n);
    for t in &mut texts {
        t.transform = view * t.transform;
    }
    texts
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;

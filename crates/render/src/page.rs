//! One printed page as a picture: slides in boxes, ruled lines and laid-out text on white paper.
//! The PDF writer and this function are given the same page, so a preview shows what is printed.

use deckcraft_model::Presentation;
use kurbo::{Affine, Point, Rect};
use vello_cpu::RenderContext;

use crate::renderer::{RENDERER, Renderer};
use crate::{Image, MAX_SIDE, PlacedText, RenderOpts, color};

/// What stands on a page, in points from its top left corner.
pub struct PageArt<'a> {
    pub size: (f64, f64),
    /// Slide indices with their boxes.
    pub slides: &'a [(usize, Rect)],
    /// Colour and width of the line around each slide.
    pub frame: Option<(deckcraft_color::Rgba, f64)>,
    pub rules: &'a [(Point, Point)],
    /// Colour and width of `rules`.
    pub rule: (deckcraft_color::Rgba, f64),
    pub texts: &'a [PlacedText],
}

/// Draws `page` at `scale` pixels per point. The slides are drawn at the size they have there. A
/// panic inside the renderer leaves out what stands on the paper besides the slides (logged).
pub fn render_page(pres: &Presentation, page: &PageArt<'_>, scale: f64, opts: &RenderOpts) -> Image {
    let side = |v: f64| (v * scale).round().clamp(1.0, f64::from(MAX_SIDE)) as u16;
    let (w, h) = (side(page.size.0), side(page.size.1));
    let mut out = Image { width: u32::from(w), height: u32::from(h), pixels: vec![255; usize::from(w) * usize::from(h) * 4] };
    let slide_w = pres.slide_size.width.max(1.0);
    for (i, b) in page.slides {
        let img = crate::render_slide(pres, *i, &RenderOpts { scale: b.width() * scale / slide_w, ..opts.clone() });
        over(&mut out, &img, (b.x0 * scale).round() as i64, (b.y0 * scale).round() as i64);
    }
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut ctx = RenderContext::new_with(w, h, vello_cpu::RenderSettings { num_threads: 0, ..Default::default() });
        let view = Affine::scale(scale);
        let line = |ctx: &mut RenderContext, path: &kurbo::BezPath, (c, width): (deckcraft_color::Rgba, f64)| {
            ctx.set_transform(view);
            ctx.set_paint(color(c, 1.0));
            ctx.set_stroke(kurbo::Stroke::new(width));
            ctx.stroke_path(path);
        };
        if let Some(frame) = page.frame {
            for (_, b) in page.slides {
                line(&mut ctx, &kurbo::Shape::to_path(b, 0.1), frame);
            }
        }
        for (a, b) in page.rules {
            line(&mut ctx, &kurbo::Shape::to_path(&kurbo::Line::new(*a, *b), 0.1), page.rule);
        }
        for t in page.texts {
            // The turn of the text is in its transform already.
            let layout = deckcraft_text::TextLayout { rotation: 0.0, ..t.layout.clone() };
            crate::draw_layout(&mut ctx, &layout, layout.inner, view * t.transform);
        }
        RENDERER.with(|r| r.borrow_mut().finish(ctx, w, h))
    }));
    match drawn {
        Ok(img) => over(&mut out, &img, 0, 0),
        Err(_) => {
            log::error!("drawing a printed page panicked; its slides only");
            RENDERER.with(|r| *r.borrow_mut() = Renderer::default());
        }
    }
    out
}

/// Lays premultiplied `top` over the opaque `under` with its corner at (`x`, `y`).
fn over(under: &mut Image, top: &Image, x: i64, y: i64) {
    let (uw, tw) = (i64::from(under.width), i64::from(top.width));
    let (from, to) = ((-x).max(0), (uw - x).min(tw));
    if from >= to {
        return;
    }
    for row in 0..i64::from(top.height) {
        let at = y + row;
        if at < 0 || at >= i64::from(under.height) {
            continue;
        }
        let span = |w: i64, r: i64, a: i64, b: i64| ((r * w + a) * 4) as usize..((r * w + b) * 4) as usize;
        let (Some(dst), Some(src)) = (under.pixels.get_mut(span(uw, at, x + from, x + to)), top.pixels.get(span(tw, row, from, to))) else {
            continue;
        };
        for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
            match s[3] {
                0 => {}
                255 => *d = *s,
                a => {
                    let rest = 255 - u32::from(a);
                    for c in 0..3 {
                        d[c] = (u32::from(s[c]) + (u32::from(d[c]) * rest + 127) / 255).min(255) as u8;
                    }
                    d[3] = 255;
                }
            }
        }
    }
}

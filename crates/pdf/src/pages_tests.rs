use std::sync::Arc;

use deckcraft_model::Presentation;
use deckcraft_model::text::TextBody;
use deckcraft_render::RenderOpts;

use super::{Page, page_image, pages};
use crate::tests::{deck, opts, page_text};
use crate::{PageLayout, PdfOptions, export};

const LETTER: (f64, f64) = (612.0, 792.0);
const A4: (f64, f64) = (595.28, 841.89);

/// The words on `page`, line by line, as the runs drawn there have them.
fn words(page: &Page) -> Vec<String> {
    let mut out = Vec::new();
    for t in &page.texts {
        for run in &t.layout.runs {
            let chars: Vec<char> = t.body.paragraphs[run.para].runs.iter().flat_map(|r| r.content().chars()).collect();
            out.extend(chars[run.chars.0..run.chars.1].iter().collect::<String>().split_whitespace().map(str::to_string));
        }
    }
    out
}

fn with_notes(slides: usize, notes: &str) -> Presentation {
    let mut p = deck(slides);
    Arc::make_mut(&mut p.slides[0]).notes = TextBody::from_text(notes);
    p
}

fn long_notes() -> (String, Vec<String>) {
    let all: Vec<String> = (0..1500).map(|i| format!("word{i}")).collect();
    // Paragraphs of different lengths, with an empty line here and there.
    let text = all.chunks(37).enumerate().map(|(i, c)| c.join(" ") + if i % 5 == 0 { "\n" } else { "" }).collect::<Vec<_>>().join("\n");
    (text, all)
}

#[test]
fn long_notes_go_on_to_more_pages_and_lose_no_word() {
    let (text, all) = long_notes();
    let p = with_notes(2, &text);
    for paper in [LETTER, A4, (LETTER.1, LETTER.0)] {
        let o = PdfOptions { paper, header_footer: false, ..opts(PageLayout::Notes) };
        let list = pages(&p, &o).unwrap();
        assert!(list.len() >= 4, "{paper:?}: {} pages", list.len());
        // The slide stands on the first of its pages only; the second slide comes after all of them.
        let slides: Vec<Vec<usize>> = list.iter().map(|p| p.slides.iter().map(|s| s.0).collect()).collect();
        assert_eq!(slides[0], [0]);
        assert_eq!(slides.last().unwrap(), &[1]);
        assert!(slides[1..slides.len() - 1].iter().all(Vec::is_empty), "{slides:?}");
        let own = &list[..list.len() - 1];
        assert_eq!(own.iter().flat_map(words).collect::<Vec<_>>(), all, "{paper:?}");
        // Every line is on the paper, clear of its edges.
        for t in own.iter().flat_map(|p| &p.texts) {
            for g in t.layout.runs.iter().flat_map(|r| &r.glyphs) {
                let at = t.transform * kurbo::Point::new(g.1, g.2);
                assert!(at.x >= 50.0 && at.x < paper.0 - 50.0 && at.y > 50.0 && at.y < paper.1 - 50.0, "{paper:?}: {at:?}");
            }
        }
        // And in the file itself.
        let bytes = export(&p, &o).unwrap();
        assert_eq!(hayro_syntax::Pdf::new(bytes.clone()).unwrap().pages().len(), list.len());
        let bare = PdfOptions { text_layer: false, ..o };
        let bytes = export(&p, &bare).unwrap();
        let written: String = (0..own.len()).map(|i| page_text(&bytes, i)).collect();
        let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        assert_eq!(squeeze(&written), squeeze(&text));
    }
}

#[test]
fn the_file_has_the_pages_of_the_list() {
    let mut p = with_notes(11, &long_notes().0);
    Arc::make_mut(&mut p.slides[3]).hidden = true;
    let mut layouts = vec![PageLayout::Slides, PageLayout::Notes];
    layouts.extend([1, 2, 3, 4, 6, 9].map(|per_page| PageLayout::Handouts { per_page }));
    for layout in layouts {
        for (slides, include_hidden) in [(None, false), (None, true), (Some(vec![1, 2, 3, 6]), false)] {
            let o = PdfOptions { slides, include_hidden, dpi: 36.0, ..opts(layout) };
            let list = pages(&p, &o).unwrap();
            let bytes = export(&p, &o).unwrap();
            let pdf = hayro_syntax::Pdf::new(bytes).unwrap();
            assert_eq!(pdf.pages().len(), list.len(), "{o:?}");
            for (made, page) in pdf.pages().iter().zip(&list) {
                let (w, h) = made.render_dimensions();
                assert!((f64::from(w) - page.size.0).abs() < 0.1 && (f64::from(h) - page.size.1).abs() < 0.1, "{o:?}");
            }
        }
    }
}

#[test]
fn a_word_longer_than_the_line_is_broken() {
    let word = "x".repeat(400);
    let list = pages(&with_notes(1, &word), &PdfOptions { header_footer: false, ..opts(PageLayout::Notes) }).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(words(&list[0]).concat(), word);
    assert!(list[0].texts[0].layout.runs.iter().all(|r| r.glyphs.iter().all(|g| g.1 < LETTER.0 - 144.0)));
}

#[test]
fn notes_that_end_in_empty_lines_make_no_empty_page() {
    for text in [String::new(), "\n".repeat(200), format!("Hello{}", "\n".repeat(200))] {
        assert_eq!(pages(&with_notes(1, &text), &opts(PageLayout::Notes)).unwrap().len(), 1, "{text:?}");
    }
    // Two words far apart: both are printed, and no page between them is empty.
    let far = format!("Hello{}there", "\n".repeat(500));
    let list = pages(&with_notes(1, &far), &PdfOptions { header_footer: false, ..opts(PageLayout::Notes) }).unwrap();
    assert_eq!(list.iter().map(words).collect::<Vec<_>>(), [["Hello"], ["there"]]);
}

#[test]
fn the_page_number_goes_with_the_header_and_footer() {
    let p = deck(5);
    for layout in [PageLayout::Notes, PageLayout::Handouts { per_page: 2 }] {
        let shown = pages(&p, &opts(layout)).unwrap();
        let last = |page: &Page| page.texts.last().map(|t| t.body.text());
        assert!(shown.iter().enumerate().all(|(i, page)| last(page) == Some((i + 1).to_string())), "{layout:?}");
        let without = pages(&p, &PdfOptions { header_footer: false, ..opts(layout) }).unwrap();
        assert!(without.iter().enumerate().all(|(i, page)| last(page) != Some((i + 1).to_string())), "{layout:?}");
        assert_eq!(shown.len(), without.len());
    }
}

/// The picture for a preview: the slide in its box, the line around it, the rules and the words.
#[test]
fn the_picture_shows_what_the_page_holds() {
    let p = with_notes(3, "Hello there");
    let ink = |img: &deckcraft_render::Image, r: kurbo::Rect, k: f64| {
        let (mut n, all) = (0, |v: f64| (v * k).round() as u32);
        for y in all(r.y0)..all(r.y1) {
            for x in all(r.x0)..all(r.x1) {
                n += usize::from(img.pixel(x, y)[0] < 0xF5);
            }
        }
        n
    };
    for k in [0.5, 1.0, 2.0] {
        let o = opts(PageLayout::Handouts { per_page: 3 });
        let page = &pages(&p, &o).unwrap()[0];
        let img = page_image(&p, page, k, &RenderOpts::default());
        assert_eq!((img.width, img.height), ((612.0 * k) as u32, (792.0 * k) as u32));
        assert!(img.pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 255), "white paper everywhere");
        for (_, b) in &page.slides {
            let top = kurbo::Rect::new(b.x0 + 10.0, b.y0 - 2.0, b.x1 - 10.0, b.y0 + 2.0);
            assert!(ink(&img, top, k) > 0, "the line around the slide at {k}");
            assert!(ink(&img, kurbo::Rect::new(b.x1 + 24.0, b.y0, 558.0, b.y1), k) > 0, "the ruled lines at {k}");
        }
        assert_eq!(ink(&img, kurbo::Rect::new(0.0, 0.0, 612.0, 40.0), k), 0, "the margin is empty");

        let plain = &pages(&p, &PdfOptions { frame_slides: false, header_footer: false, ..opts(PageLayout::Notes) }).unwrap()[0];
        let img = page_image(&p, plain, k, &RenderOpts::default());
        let b = plain.slides[0].1;
        assert!(ink(&img, kurbo::Rect::new(72.0, b.y1 + 30.0, 540.0, b.y1 + 60.0), k) > 0, "the notes at {k}");
        assert_eq!(ink(&img, kurbo::Rect::new(0.0, b.y1 + 70.0, 612.0, 792.0), k), 0, "nothing under them");
    }
}

/// Letters the house font hasn't got are printed too, in a font that has them.
#[test]
fn notes_use_the_fonts_their_letters_need() {
    let list = pages(&with_notes(1, "Plain \u{5e9}\u{5dc}\u{5d5}\u{5dd}"), &PdfOptions { header_footer: false, ..opts(PageLayout::Notes) }).unwrap();
    assert_eq!(words(&list[0]).len(), 2);
}

/// A paragraph that starts in a right-to-left alphabet stands at the right, also on the next page; the others
/// stay at the left.
#[test]
fn right_to_left_notes_stand_at_the_right() {
    let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
    let text = format!("Plain\n{}", vec![hebrew; 80].join("\n"));
    let list = pages(&with_notes(1, &text), &PdfOptions { paper: LETTER, header_footer: false, ..opts(PageLayout::Notes) }).unwrap();
    assert!(list.len() >= 2, "control: {} pages", list.len());
    let (mut left, mut right) = (0, 0);
    for t in list.iter().flat_map(|p| &p.texts) {
        for run in &t.layout.runs {
            let xs: Vec<f64> = run.glyphs.iter().map(|g| (t.transform * kurbo::Point::new(g.1, g.2)).x).collect();
            if run.para == 0 {
                assert!(xs.iter().all(|x| *x < LETTER.0 / 2.0), "{xs:?}");
                left += 1;
            } else {
                assert!(xs.iter().all(|x| *x > LETTER.0 / 2.0 && *x < LETTER.0 - 50.0), "{xs:?}");
                right += 1;
            }
        }
    }
    assert!(left == 1 && right >= 80, "{left} {right}");
}

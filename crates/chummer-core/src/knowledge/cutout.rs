//! Where on a book's pages an entry is printed: the parts of the pages to
//! show as pictures ("cutouts"), so a table or a stat block is seen as the
//! book sets it.
//!
//! With the entry's text, its words are looked for on the pages in runs of
//! a few, and the lines they stand in are joined to blocks. Without one,
//! the block under the heading that is the name.

use super::pdf::{loose_names, name_variants, words};
use super::pdfium::Glyph;

/// A page's characters: its number, its size in points.
pub struct PageText {
    pub page: u32,
    pub size: (f32, f32),
    pub glyphs: Vec<Glyph>,
}

/// A part of a page, in points from its top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub page: u32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Cut {
    fn join(&mut self, o: &Cut) {
        self.left = self.left.min(o.left);
        self.top = self.top.min(o.top);
        self.right = self.right.max(o.right);
        self.bottom = self.bottom.max(o.bottom);
    }

    /// How much of the narrower one's width both cover.
    fn beside(&self, o: &Cut) -> f32 {
        let both = self.right.min(o.right) - self.left.max(o.left);
        both / (self.right - self.left).min(o.right - o.left).max(1.0)
    }

    /// The room between them, top to bottom (0: they overlap).
    fn gap(&self, o: &Cut) -> f32 {
        (o.top - self.bottom).max(self.top - o.bottom).max(0.0)
    }
}

struct Word {
    text: String,
    line: usize,
}

struct Line {
    at: Cut,
    size: f32,
    font: String,
    /// What it starts with in its first font: still that, or a label
    /// ("Name:") or not.
    lead: Option<bool>,
}

/// Room beside a cutout, and under it (points: less than to the next
/// line; the characters' boxes have their own over them).
const PAD: f32 = 7.0;
const PAD_Y: f32 = 2.0;
/// Cutouts of one entry at most.
const MOST: usize = 6;
/// An entry with no text: this much under its heading at most.
const UNDER: f32 = 300.0;

fn read(p: &PageText, ws: &mut Vec<Word>, lines: &mut Vec<Line>) {
    let first = lines.len();
    let mut open = false;
    for g in &p.glyphs {
        if g.generated || g.ch.is_whitespace() {
            open = false;
            continue;
        }
        let at = Cut { page: p.page, left: g.left, top: g.top, right: g.right, bottom: g.bottom };
        let same = lines.len() > first && lines.last().is_some_and(|l| (l.at.bottom - g.bottom).abs() < l.size.max(g.size) * 0.5 && g.left > l.at.left - 2.0 && g.left - l.at.right < l.size.max(g.size) * 1.6);
        if same {
            let l = lines.last_mut().expect("one");
            l.at.join(&at);
            l.size = l.size.max(g.size);
        } else {
            lines.push(Line { at, size: g.size, font: g.font.clone(), lead: None });
            open = false;
        }
        let l = lines.last_mut().expect("one");
        if l.lead.is_none() && (g.ch == ':' || g.font != l.font) {
            l.lead = Some(g.ch == ':');
        }
        if !g.ch.is_alphanumeric() {
            open = false;
            continue;
        }
        if !open {
            ws.push(Word { text: String::new(), line: lines.len() - 1 });
            open = true;
        }
        ws.last_mut().expect("one").text.extend(g.ch.to_lowercase());
    }
}

fn plain(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// The lines a heading that is `title` stands in, the largest first.
fn headings(ws: &[Word], lines: &[Line], title: &str) -> Vec<(usize, usize)> {
    // (Its own name first, then the ways a book may shorten it.)
    let mut names = name_variants(title);
    names.extend(loose_names(title));
    names.iter().map(|n| headings_of(ws, lines, n)).find(|h| !h.is_empty()).unwrap_or_default()
}

fn headings_of(ws: &[Word], lines: &[Line], want: &[String]) -> Vec<(usize, usize)> {
    if want.is_empty() {
        return Vec::new();
    }
    // (As the parser compares names: no articles, no plural s.)
    let has: Vec<(String, usize)> = ws.iter().filter_map(|w| words(&w.text).pop().map(|t| (t, w.line))).collect();
    let mut out: Vec<(usize, usize)> = has
        .windows(want.len())
        .filter(|run| run.iter().zip(want).all(|(a, b)| a.0 == *b) && run.last().expect("words").1 - run[0].1 <= 1)
        .map(|run| (run[0].1, run.last().expect("words").1))
        // (It starts its line.)
        .filter(|&(a, _)| ws.iter().find(|w| w.line == a).is_some_and(|w| words(&w.text).first() == want.first() || words(&w.text).is_empty()))
        .collect();
    out.sort_by(|a, b| lines[b.0].size.total_cmp(&lines[a.0].size));
    out.dedup();
    out
}

/// The parts of `pages` (in order) that hold the entry `title`: where its
/// `text` stands, or without one what is under its heading.
pub fn cut(pages: &[PageText], title: &str, text: Option<&str>) -> Vec<Cut> {
    let (mut ws, mut lines) = (Vec::new(), Vec::new());
    for p in pages {
        read(p, &mut ws, &mut lines);
    }
    let heads = headings(&ws, &lines, title);
    let mut out = match text.map(plain).filter(|t| t.len() >= 3) {
        Some(t) => by_text(&ws, &lines, &t, text.is_some_and(|t| t.contains('\t')), &heads),
        None => {
            let named = words(title).len();
            heads.first().and_then(|h| under(&lines, *h, ws.iter().filter(|w| w.line == h.1).count() > named + 2)).into_iter().collect()
        }
    };
    out.truncate(MOST);
    for c in &mut out {
        let (w, h) = pages.iter().find(|p| p.page == c.page).map_or((f32::MAX, f32::MAX), |p| p.size);
        *c = Cut { page: c.page, left: (c.left - PAD).max(0.0), top: c.top, right: (c.right + PAD).min(w), bottom: (c.bottom + PAD_Y).min(h) };
    }
    out
}

fn by_text(ws: &[Word], lines: &[Line], text: &[String], table: bool, heads: &[(usize, usize)]) -> Vec<Cut> {
    let n = if table { 2 } else { 4.min(text.len()) };
    let runs: std::collections::HashSet<&[String]> = text.windows(n).collect();
    let mut hits = vec![0usize; lines.len()];
    let has: Vec<String> = ws.iter().map(|w| w.text.clone()).collect();
    let mut on = vec![false; ws.len()];
    for (i, w) in has.windows(n).enumerate() {
        if runs.contains(w) {
            on[i..i + n].fill(true);
        }
    }
    for (w, _) in ws.iter().zip(&on).filter(|x| *x.1) {
        hits[w.line] += 1;
    }
    // Blocks of lines one under the other.
    let mut blocks: Vec<(Cut, usize)> = lines.iter().zip(&hits).filter(|(_, h)| **h > 0).map(|(l, h)| (l.at, *h)).collect();
    let size = |c: &Cut| (c.bottom - c.top).clamp(6.0, 14.0);
    loop {
        let mut joined = false;
        let mut i = 0;
        while i < blocks.len() {
            let mut j = i + 1;
            while j < blocks.len() {
                let (a, b) = (&blocks[i].0, &blocks[j].0);
                // (A table's title, header and row may stand far apart.)
                let room = if table { 420.0 } else { size(a).max(size(b)) * 1.9 };
                if a.page == b.page && a.beside(b) > 0.4 && a.gap(b) <= room {
                    let (b, h) = blocks.remove(j);
                    blocks[i].0.join(&b);
                    blocks[i].1 += h;
                    joined = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !joined {
            break;
        }
    }
    // A few words that also stand elsewhere are not the entry.
    let most = blocks.iter().map(|b| b.1).max().unwrap_or(0);
    blocks.retain(|b| b.1 * 8 >= most && (b.1 >= 6 || b.1 == most));
    let mut out: Vec<Cut> = blocks.into_iter().map(|b| b.0).collect();
    for c in &mut out {
        // Its lines whole, and the name above it.
        for l in lines.iter().filter(|l| l.at.page == c.page && l.at.top < c.bottom - 2.0 && l.at.bottom > c.top + 2.0).map(|l| l.at).collect::<Vec<_>>() {
            if l.beside(c) > 0.6 {
                c.join(&l);
            }
        }
        for h in heads {
            for l in [&lines[h.0], &lines[h.1]] {
                if l.at.page == c.page && l.at.bottom <= c.top + 4.0 && l.at.gap(c) < 30.0 && l.at.beside(c) > 0.6 {
                    c.join(&l.at);
                }
            }
        }
    }
    out
}

/// What is under a heading in its column, to the next heading like it.
fn under(lines: &[Line], (a, b): (usize, usize), run_in: bool) -> Option<Cut> {
    let head = &lines[b];
    let mut c = lines[a].at;
    c.join(&head.at);
    let mut more = run_in;
    let mut below: Vec<&Line> = lines.iter().filter(|l| l.at.page == c.page && l.at.top >= c.bottom - 3.0 && l.at.left < c.left + 40.0 && l.at.right > c.left).collect();
    below.sort_by(|x, y| x.at.top.total_cmp(&y.at.top));
    for l in below {
        // ("Name: text" goes to the next line that starts in its font or
        // to a larger one; a heading to the next like it.)
        let next = l.font == head.font && (l.size - head.size).abs() < 0.6 && l.at.left <= c.left + 20.0 && (if run_in { l.lead == Some(true) } else { l.at.gap(&c) > 3.0 }) || l.size > head.size + 1.2;
        if l.at.top - c.bottom > 40.0 || l.at.bottom - lines[a].at.top > UNDER || next {
            break;
        }
        c.join(&l.at);
        more = true;
    }
    // (Only the name, in a table: nothing to show.)
    more.then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of text as characters, 10 points tall.
    fn page(n: u32, lines: &[(f32, f32, f32, &str)]) -> PageText {
        let mut glyphs = Vec::new();
        for &(x, y, size, t) in lines {
            for (i, ch) in t.chars().enumerate() {
                let left = x + i as f32 * size * 0.5;
                glyphs.push(Glyph { ch, left, top: y, right: left + size * 0.5, bottom: y + size, size, font: if size > 10.0 { "Head" } else { "Body" }.into(), bold: false, italic: false, color: String::new(), generated: false, baseline: y + size, origin: left });
            }
        }
        PageText { page: n, size: (600.0, 800.0), glyphs }
    }

    #[test]
    fn an_entry_is_cut_out_of_its_column() {
        let p = page(
            7,
            &[
                (40.0, 100.0, 14.0, "GLOW WIDGET"),
                (40.0, 120.0, 10.0, "A widget that glows in the dark and"),
                (40.0, 132.0, 10.0, "hums when it is shaken by the owner."),
                (40.0, 160.0, 14.0, "OTHER GADGET"),
                (40.0, 180.0, 10.0, "Nothing about the thing above here."),
                (320.0, 120.0, 10.0, "Another column says something else."),
            ],
        );
        let whole = cut(std::slice::from_ref(&p), "Glow Widget", Some("GLOW WIDGET\n\nA widget that glows in the dark and hums when it is shaken by the owner."));
        assert_eq!(whole, cut(&[p], "Glow Widgets", None), "the text and the heading give the same part");
        let [c] = whole.as_slice() else { panic!("{whole:?}") };
        assert!(c.page == 7 && c.top <= 100.0 && c.bottom > 142.0 && c.bottom < 160.0 && c.right < 320.0, "{c:?}");
    }

    #[test]
    fn a_text_over_two_columns_is_two_parts() {
        let p = page(3, &[(40.0, 700.0, 10.0, "First the widget is filled with the oil"), (320.0, 60.0, 10.0, "then the owner waits until it hums well")]);
        assert_eq!(cut(&[p], "Filling", Some("First the widget is filled with the oil then the owner waits until it hums well")).len(), 2);
    }
}

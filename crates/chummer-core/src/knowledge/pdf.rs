//! Cut an item's entry out of a sourcebook page.
//!
//! Input is poppler's `pdftohtml -xml` output: every text line with its
//! position, font and bold runs. That is what tells a heading from body
//! text, which plain `pdftotext` output cannot.
//!
//! An entry starts at the item's name, either a heading of its own
//! ("SPELL NAME" in a heading font) or a bold run-in at the start of a
//! paragraph ("Item Name: text ..."), and runs to the next heading of the
//! same or a higher level. On the way it follows the columns in reading
//! order, onto the next column and page, and leaves out what is not body
//! text: page furniture, captions, tables and sidebars.
//!
//! When the name is not found, or found more than once in the same way,
//! nothing is returned: a wrong entry is worse than none.

use std::sync::Arc;

/// A font as poppler reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    pub size: f32,
    pub family: String,
    pub color: String,
}

impl Font {
    fn white(&self) -> bool {
        let c = self.color.trim_start_matches('#').to_ascii_lowercase();
        // Light text is on a dark box: table rows, banners, page furniture.
        u32::from_str_radix(&c, 16).is_ok_and(|v| ((v >> 16) & 0xff) > 0xd0 && ((v >> 8) & 0xff) > 0xd0 && (v & 0xff) > 0xd0)
    }

    /// The family without poppler's subset prefix (`ABCDEF+`).
    fn base(&self) -> &str {
        self.family.split_once('+').map_or(&self.family, |(_, f)| f)
    }

    fn bold_by_name(&self) -> bool {
        let f = self.base().to_ascii_lowercase();
        ["bold", "black", "heavy", "semibold", "demi"].iter().any(|w| f.contains(w))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
}

/// One line of text as poppler placed it.
#[derive(Debug, Clone)]
pub struct Line {
    pub top: f32,
    pub left: f32,
    pub width: f32,
    pub height: f32,
    pub font: Arc<Font>,
    pub spans: Vec<Span>,
}

impl Line {
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }

    fn right(&self) -> f32 {
        self.left + self.width
    }
}

#[derive(Debug, Clone, Default)]
pub struct Page {
    /// The PDF page number (1-based).
    pub number: u32,
    pub width: f32,
    pub height: f32,
    pub lines: Vec<Line>,
}

/// Parse `pdftohtml -xml` output into pages.
pub fn parse_xml(xml: &str) -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    let mut fonts: std::collections::HashMap<String, Arc<Font>> = std::collections::HashMap::new();
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[1..end];
        if let Some(t) = tag.strip_prefix("page ") {
            pages.push(Page {
                number: attr(t, "number").and_then(|v| v.parse().ok()).unwrap_or(0),
                width: attr(t, "width").and_then(|v| v.parse().ok()).unwrap_or(0.0),
                height: attr(t, "height").and_then(|v| v.parse().ok()).unwrap_or(0.0),
                lines: Vec::new(),
            });
            rest = &rest[end + 1..];
        } else if let Some(t) = tag.strip_prefix("fontspec ") {
            let f = Font {
                size: attr(t, "size").and_then(|v| v.parse().ok()).unwrap_or(0.0),
                family: attr(t, "family").map(|s| unescape(&s)).unwrap_or_default(),
                color: attr(t, "color").unwrap_or_default(),
            };
            fonts.insert(attr(t, "id").unwrap_or_default(), Arc::new(f));
            rest = &rest[end + 1..];
        } else if let Some(t) = tag.strip_prefix("text ") {
            let Some(close) = rest.find("</text>") else { break };
            let inner = &rest[end + 1..close];
            let num = |k: &str| attr(t, k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let font = fonts.get(&attr(t, "font").unwrap_or_default()).cloned().unwrap_or_else(|| Arc::new(Font { size: 0.0, family: String::new(), color: String::new() }));
            let spans = spans(inner, font.bold_by_name());
            if let Some(p) = pages.last_mut() {
                if spans.iter().any(|s| !s.text.trim().is_empty()) {
                    p.lines.push(Line { top: num("top"), left: num("left"), width: num("width"), height: num("height"), font, spans });
                }
            }
            rest = &rest[close + 7..];
        } else {
            rest = &rest[end + 1..];
        }
    }
    pages
}

/// An attribute's value in a tag's text.
fn attr(tag: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let mut from = 0;
    while let Some(i) = tag[from..].find(&key) {
        let at = from + i;
        // A whole attribute name, not the end of a longer one.
        if at == 0 || tag.as_bytes()[at - 1] == b' ' {
            let v = &tag[at + key.len()..];
            return v.find('"').map(|e| v[..e].to_owned());
        }
        from = at + key.len();
    }
    None
}

/// A text element's content as runs of bold and italic text.
fn spans(inner: &str, bold_font: bool) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let (mut bold, mut italic) = (0i32, 0i32);
    let mut rest = inner;
    let mut push = |text: &str, bold: bool, italic: bool| {
        if text.is_empty() {
            return;
        }
        let text = unescape(text);
        match out.last_mut() {
            Some(l) if l.bold == bold && l.italic == italic => l.text.push_str(&text),
            _ => out.push(Span { text, bold, italic }),
        }
    };
    while !rest.is_empty() {
        let Some(i) = rest.find('<') else {
            push(rest, bold > 0 || bold_font, italic > 0);
            break;
        };
        push(&rest[..i], bold > 0 || bold_font, italic > 0);
        let Some(e) = rest[i..].find('>') else { break };
        match &rest[i + 1..i + e] {
            "b" => bold += 1,
            "/b" => bold -= 1,
            "i" => italic += 1,
            "/i" => italic -= 1,
            _ => {}
        }
        rest = &rest[i + e + 1..];
    }
    out
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(semi) = tail.find(';').filter(|&j| j <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..semi];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") => u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32),
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match c {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=semi]),
        }
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Layout: rows in reading order
// ---------------------------------------------------------------------------

/// Lines that sit on one visual row of one column, joined.
#[derive(Debug, Clone)]
struct Row {
    page: u32,
    col: usize,
    top: f32,
    left: f32,
    right: f32,
    height: f32,
    font: Arc<Font>,
    spans: Vec<Span>,
    /// Every line of the row is in the body font.
    body: bool,
    /// The left edge of the row's column (body text) on its page.
    col_left: f32,
    page_h: f32,
}

impl Row {
    fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }

    /// The bold text the row starts with ("Item Name:").
    fn lead_bold(&self) -> String {
        let mut s = String::new();
        for sp in &self.spans {
            if sp.bold || (sp.text.trim().is_empty() && !s.is_empty()) {
                s.push_str(&sp.text);
            } else {
                break;
            }
        }
        s
    }

    fn all_bold(&self) -> bool {
        self.spans.iter().all(|s| s.bold || s.text.trim().is_empty())
    }

    fn style(&self) -> (String, i32, String, bool) {
        (self.font.base().to_owned(), (self.font.size * 2.0).round() as i32, self.font.color.to_ascii_lowercase(), self.all_bold())
    }
}

/// How much text each font sets, over the pages of a book seen so far.
/// The body font is the one with the most; it is a property of the book,
/// so it is counted over many pages (some pages are mostly sidebars).
#[derive(Debug, Clone, Default)]
pub struct FontCount(std::collections::HashMap<(String, i32), usize>);

impl FontCount {
    pub fn add(&mut self, page: &Page) {
        for l in &page.lines {
            if l.font.white() {
                continue;
            }
            let n: usize = l.spans.iter().filter(|s| !s.bold).map(|s| s.text.chars().count()).sum();
            *self.0.entry((l.font.base().to_owned(), (l.font.size * 2.0).round() as i32)).or_default() += n;
        }
    }

    /// The body font: family and size.
    pub fn body(&self) -> Option<(String, f32)> {
        self.0.iter().max_by_key(|(k, n)| (**n, k.1)).map(|((f, s), _)| (f.clone(), *s as f32 / 2.0))
    }
}

fn body_font(pages: &[Page]) -> Option<(String, f32)> {
    let mut c = FontCount::default();
    pages.iter().for_each(|p| c.add(p));
    c.body()
}

/// The rows of a page in reading order: bands split by full-width lines,
/// and in each band the columns left to right, top to bottom.
fn rows(page: &Page, body: &(String, f32)) -> Vec<Row> {
    let (w, h) = (page.width.max(1.0), page.height.max(1.0));
    let is_body = |l: &Line| (l.font.base() == body.0 && (l.font.size - body.1).abs() <= 0.6 || is_bullet(&l.text())) && !l.font.white();
    // Page furniture (running heads, page numbers) sits in the margins.
    let lines: Vec<&Line> = page.lines.iter().filter(|l| l.top > h * 0.045 && l.top + l.height < h * 0.955).collect();
    // Column edges from where body lines start.
    let mut lefts: Vec<f32> = lines.iter().filter(|l| is_body(l) && l.width > w * 0.15).map(|l| l.left).collect();
    lefts.sort_by(f32::total_cmp);
    let mut cols: Vec<(f32, usize)> = Vec::new();
    for x in lefts {
        match cols.last_mut() {
            Some((c, n)) if x - *c < w * 0.06 => *n += 1,
            _ => cols.push((x, 1)),
        }
    }
    // Columns are edges many lines start at (not indents, not stray lines).
    let total: usize = cols.iter().map(|c| c.1).sum();
    let mut edges: Vec<f32> = cols.iter().filter(|c| c.1 * 12 >= total.max(1)).map(|c| c.0).collect();
    if edges.is_empty() {
        edges.push(0.0);
    }
    let col_of = |l: &Line| {
        let x = l.left + 4.0;
        edges.iter().rposition(|&e| x >= e - w * 0.03).unwrap_or(0)
    };
    let full = |l: &Line| edges.len() > 1 && l.width > w * 0.55;
    // Bands: full-width lines split the page top to bottom.
    let mut splits: Vec<f32> = lines.iter().filter(|l| full(l)).map(|l| l.top).collect();
    splits.sort_by(f32::total_cmp);
    let band_of = |l: &Line| splits.iter().filter(|&&t| t <= l.top + 0.5).count();
    // (band, column, top, left): reading order.
    type Key = (usize, usize, i64, i64);
    let mut keyed: Vec<(Key, &Line)> = lines
        .iter()
        .map(|l| {
            let band = band_of(l);
            let col = if full(l) { 0 } else { col_of(l) };
            ((band * 2 + usize::from(!full(l)), col, (l.top * 10.0) as i64, (l.left * 10.0) as i64), *l)
        })
        .collect();
    keyed.sort_by_key(|(k, _)| *k);
    // Join lines on the same row of the same column.
    let mut out: Vec<Row> = Vec::new();
    for ((band, col, ..), l) in keyed {
        let col_left = if full(l) { edges[0] } else { edges[col] };
        let col = band * 16 + col;
        if let Some(r) = out.last_mut() {
            // (Not body text and a box beside it.)
            if r.col == col && (r.top - l.top).abs() < l.height.min(r.height) * 0.5 && l.left >= r.right - 2.0 && r.body == is_body(l) {
                let gap = l.left - r.right;
                let ends_space = r.spans.last().is_some_and(|s| s.text.ends_with(' '));
                if gap > 1.5 && !ends_space && !l.spans.first().is_some_and(|s| s.text.starts_with(' ')) {
                    r.spans.push(Span { text: " ".into(), bold: false, italic: false });
                }
                r.spans.extend(l.spans.iter().cloned());
                r.right = l.right();
                r.body &= is_body(l);
                continue;
            }
        }
        out.push(Row { page: page.number, col, top: l.top, left: l.left, right: l.right(), height: l.height, font: l.font.clone(), spans: l.spans.clone(), body: is_body(l), col_left, page_h: h });
    }
    out
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// A name as words: lower case, letters and digits, without articles,
/// and a plural `s` dropped ("Chemical Glands" = "chemical gland").
pub fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .filter(|w| !matches!(w.as_str(), "a" | "an" | "the" | "of"))
        .map(|w| if w.len() > 4 && w.ends_with('s') && !w.ends_with("ss") { w[..w.len() - 1].to_owned() } else { w })
        .collect()
}

/// The ways a data record's name may be printed as a heading.
pub fn name_variants(name: &str) -> Vec<Vec<String>> {
    let mut v: Vec<Vec<String>> = Vec::new();
    let mut add = |s: &str| {
        let w = words(s);
        if !w.is_empty() && !v.contains(&w) {
            v.push(w);
        }
    };
    add(name);
    let no_brackets = strip_brackets(name);
    add(&no_brackets);
    // "Item, Variant" and "Kind: Item".
    if let Some((a, _)) = no_brackets.split_once(',') {
        add(a);
    }
    if let Some((_, b)) = no_brackets.split_once(':') {
        add(b);
    }
    v
}

/// The name without `(...)` and `[...]` parts.
fn strip_brackets(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How well a heading names the item, best highest: (level, words).
/// Level 3: the same words. 2: the heading is the name's start ("Colt
/// Manhunter" for "Colt Manhunter A1", a maker's section for its
/// models), or the name and one or two more words ("Flash-bang
/// grenades").
/// 1: two or more of the name's words in a row ("Drone Rack" for
/// "Landing Drone Rack"; headings only, not run-ins), or the name less
/// one word, of three or more ("Hidden Arm Slide" for "Hidden Gun Arm
/// Slide").
fn score(heading: &str, variants: &[Vec<String>], run_in: bool) -> Option<(u8, usize)> {
    let t = heading.trim().trim_end_matches([':', '.', '—', '–', '-']).trim();
    let mut hs = vec![words(t), words(&strip_brackets(t))];
    // "Complex Form: Name" headings.
    if !run_in {
        if let Some((_, after)) = t.rsplit_once(':') {
            hs.push(words(after));
        }
    }
    hs.dedup();
    let mut best: Option<(u8, usize)> = None;
    for h in hs.iter().filter(|h| !h.is_empty()) {
        for v in variants {
            let level = if same_words(h, v) || h.concat() == v.concat() {
                3
            } else if (h.len() < v.len() && same_words(h, &v[..h.len()]) && h.concat().chars().count() >= 4) || (h.len() > v.len() && h.len() <= v.len() + 2 && same_words(&h[..v.len()], v)) {
                2
            } else if (!run_in && h.len() >= 2 && h.len() < v.len() && v.windows(h.len()).any(|w| same_words(w, h))) || (h.len() >= 3 && h.len() + 1 == v.len() && (0..v.len()).any(|skip| v.iter().enumerate().filter(|(i, _)| *i != skip).map(|(_, w)| w).eq(h.iter()))) {
                1
            } else {
                continue;
            };
            best = best.max(Some((level, h.len())));
        }
    }
    best
}

/// Word lists that are the same, allowing one wrong letter in long
/// words (a typo in the book: "Techomancer").
fn same_words(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y || (x.chars().count() >= 7 && y.chars().count() >= 7 && near_word(x, y)))
}

/// At most one letter added, left out or changed.
fn near_word(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (a, b) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if b.len() - a.len() > 1 {
        return false;
    }
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if a.len() == b.len() {
        a[pre + 1..] == b[pre + 1..]
    } else {
        a[pre..] == b[pre + 1..]
    }
}

// ---------------------------------------------------------------------------
// Extraction
// ---------------------------------------------------------------------------

/// The result of looking for an entry.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Found(Found),
    /// The name is not on these pages as a heading.
    NotFound,
    /// The name is there more than once, equally likely.
    Ambiguous,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub text: String,
    /// The PDF page the entry starts on.
    pub page: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Anchor {
    /// "Name: text" at the start of a paragraph.
    RunIn,
    /// A heading line of its own; `lines` rows long.
    Heading { lines: usize },
}

/// Find the entry for `name` starting on PDF page `page` (or the page
/// before or after) and return its text. `pages` holds that page and the
/// ones after it the entry may run on to.
pub fn extract(pages: &[Page], page: u32, name: &str) -> Outcome {
    let Some(body) = body_font(pages) else { return Outcome::NotFound };
    let mut vocab = Vocab::default();
    pages.iter().for_each(|p| vocab.add_page(p));
    match extract_with(pages, page, name, &body) {
        Outcome::Found(f) => Outcome::Found(Found { text: finish(&f.text, &vocab), ..f }),
        o => o,
    }
}

/// [`extract`] with the book's body font (see [`FontCount`]), and the
/// text not yet [`finish`]ed.
pub fn extract_with(pages: &[Page], page: u32, name: &str, body: &(String, f32)) -> Outcome {
    let body = body.clone();
    let mut all: Vec<Row> = Vec::new();
    let mut ordered: Vec<&Page> = pages.iter().collect();
    ordered.sort_by_key(|p| p.number);
    for p in ordered {
        all.extend(rows(p, &body));
    }
    let variants = name_variants(name);
    // The record's page first, then the page after and before.
    for p in [page, page + 1, page.saturating_sub(1)] {
        match anchor(&all, p, &variants, &body) {
            Some(Ok((i, a))) => return Outcome::Found(Found { text: collect(&all, i, a, &body), page: p }),
            Some(Err(())) => return Outcome::Ambiguous,
            None => {}
        }
    }
    Outcome::NotFound
}

/// The rows of `pages` in reading order with what the parser makes of
/// them, and the anchors it finds for `name` (for checking an import).
pub fn explain(pages: &[Page], name: &str, body: Option<&(String, f32)>) -> String {
    let Some(body) = body.cloned().or_else(|| body_font(pages)) else { return "no text".into() };
    let mut out = format!("body font: {} {}\n", body.0, body.1);
    let variants = name_variants(name);
    let mut all: Vec<Row> = Vec::new();
    for p in pages {
        all.extend(rows(p, &body));
    }
    for (i, r) in all.iter().enumerate() {
        let kind = if r.font.white() { "white" } else if is_run_in(r) { "RUNIN" } else if is_heading(r, &body) { "HEAD" } else if r.body { "body" } else { "other" };
        let sc = if is_run_in(r) { score(&r.lead_bold(), &variants, true) } else if !r.body { score(&r.text(), &variants, false) } else { None };
        out.push_str(&format!("{i:4} p{} c{:<2} {:5.0} {:5.0}/{:<4.0} {:<5} {:<24} {:?} {}\n", r.page, r.col, r.top, r.left, r.col_left, kind, format!("{} {}", r.font.base(), r.font.size), sc, r.text()));
    }
    for p in pages {
        out.push_str(&format!("anchor on {}: {:?}\n", p.number, anchor(&all, p.number, &variants, &body)));
    }
    out
}

/// The row the entry starts at, on page `p`. `Err` when ambiguous.
fn anchor(rows: &[Row], p: u32, variants: &[Vec<String>], body: &(String, f32)) -> Option<Result<(usize, Anchor), ()>> {
    let heads = heading_family(rows, body);
    let heads = heads.as_deref();
    // (score, run-in first, index, anchor)
    let mut found: Vec<((u8, usize), bool, usize, Anchor)> = Vec::new();
    for (i, r) in rows.iter().enumerate().filter(|(_, r)| r.page == p) {
        if r.font.white() {
            continue;
        }
        if r.body && !r.all_bold() {
            if is_run_in(r) {
                if let Some(sc) = score(&r.lead_bold(), variants, true) {
                    found.push((sc, true, i, Anchor::RunIn));
                }
            }
            continue;
        }
        // A heading of one or more rows in the same style, at the column's
        // edge, with body text after it (not a caption or a table title).
        if !at_column_edge(r) || r.text().chars().filter(|c| c.is_alphabetic()).count() < 2 {
            continue;
        }
        // Item headings smaller than the body text are only in the
        // book's heading font (stat box titles are in others).
        if r.font.size < body.1 - 0.6 && (Some(r.font.base()) != heads || !caps(&r.text())) {
            continue;
        }
        // Not the second row of a longer heading.
        if i.checked_sub(1).map(|j| &rows[j]).is_some_and(|q| q.style() == r.style() && q.page == r.page && r.top - q.top < r.height * 1.8 && r.top > q.top) {
            continue;
        }
        let mut text = String::new();
        let mut best: Option<((u8, usize), usize)> = None;
        for (n, h) in rows[i..].iter().take(3).enumerate() {
            if n > 0 && (h.style() != r.style() || h.page != r.page || h.top - r.top > r.height * 3.5) {
                break;
            }
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(h.text().trim());
            if let Some(sc) = score(&text, variants, false) {
                if best.is_none_or(|(b, _)| sc > b) {
                    best = Some((sc, n + 1));
                }
            }
        }
        if let Some((sc, lines)) = best {
            // Directly followed by the entry (a caption is followed by
            // whatever comes after the picture).
            let after = &rows[i + lines..];
            let last = &rows[i + lines - 1];
            let near = after.first().is_some_and(|q| {
                let close = q.page == last.page && q.col == last.col && q.top > last.top && q.top - last.top < last.height.max(q.height) * 3.5;
                // A heading at the foot of a column goes on in the next.
                close || (q.col != last.col || q.page != last.page) && last.top > page_height(rows, last.page) * 0.82
            });
            // The text after it starts a sentence (not the rest of one
            // from somewhere else on the page).
            let first_body = after.iter().take(6).find(|q| q.body);
            let starts = first_body.is_some_and(|q| !q.text().trim_start().starts_with(char::is_lowercase));
            if near && starts {
                found.push((sc, false, i, Anchor::Heading { lines }));
            }
        }
    }
    let top = found.iter().map(|f| (f.0, f.1)).max()?;
    let best: Vec<_> = found.iter().filter(|f| (f.0, f.1) == top).collect();
    match best.as_slice() {
        [one] => Some(Ok((one.2, one.3))),
        _ => Some(Err(())),
    }
}

/// The font family most headings are set in.
fn heading_family(rows: &[Row], body: &(String, f32)) -> Option<String> {
    let mut n: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for r in rows.iter().filter(|r| is_heading(r, body) && caps(&r.text())) {
        *n.entry(r.font.base()).or_default() += 1;
    }
    n.into_iter().max_by_key(|(_, c)| *c).map(|(f, _)| f.to_owned())
}

/// The height of page `p` (from its rows: the lowest row's bottom).
fn page_height(rows: &[Row], p: u32) -> f32 {
    rows.iter().filter(|r| r.page == p).map(|r| r.page_h).fold(0.0, f32::max)
}

/// A row that starts at its column's left edge (headings do; captions
/// and table cells inside the column mostly don't).
fn at_column_edge(r: &Row) -> bool {
    (r.left - r.col_left).abs() < 6.0
}

/// Upper-case letters only (a heading, not a sentence).
fn caps(s: &str) -> bool {
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase())
}

/// A list bullet by itself.
fn is_bullet(t: &str) -> bool {
    matches!(t.trim(), "•" | "●" | "▪" | "■" | "◦" | "‣")
}

/// A paragraph-starting run-in heading ("Name: ...") in body text.
fn is_run_in(r: &Row) -> bool {
    if !r.body || r.all_bold() {
        return false;
    }
    let lead = r.lead_bold();
    let t = lead.trim();
    t.len() >= 2 && t.chars().count() <= 60 && (t.ends_with(':') || r.text()[lead.len()..].trim_start().starts_with(':'))
}

/// A heading that is not body text: a heading font, at the column edge.
fn is_heading(r: &Row, body: &(String, f32)) -> bool {
    if r.body || r.font.white() || !at_column_edge(r) {
        return false;
    }
    let t = r.text();
    let t = t.trim();
    !t.is_empty() && t.chars().count() <= 80 && (caps(t) || r.all_bold()) && r.font.size >= body.1 - 0.6
}

/// How many pages after its first an entry may run on to.
pub const PAGES_AFTER: u32 = 4;

/// A title at least this much larger than the body text heads a box or
/// a section.
const TITLE: f32 = 1.4;

/// A heading at least this much larger than the body text heads a
/// section (with parts of its own), not an item.
const SECTION: f32 = 1.2;

/// The text from the anchor to the next heading of its level or higher.
fn collect(rows: &[Row], start: usize, anchor: Anchor, body: &(String, f32)) -> String {
    let first = &rows[start];
    let last_page = first.page + PAGES_AFTER;
    let mut out: Vec<(String, Brk)> = Vec::new();
    let mut prev: Option<&Row> = None;
    let mut prose = false;
    // A big title (a box, a new section) passed since the last text.
    let mut titled = false;
    let skip = match anchor {
        Anchor::Heading { lines } => lines,
        Anchor::RunIn => 0,
    };
    // The heading's own rows.
    if let Anchor::Heading { .. } = anchor {
        let title: Vec<String> = rows[start..start + skip].iter().map(|r| r.text().trim().to_owned()).collect();
        out.push((title.join(" "), Brk::Para));
    }
    let item = first.font.size < body.1 * SECTION;
    for (i, r) in rows.iter().enumerate().skip(start + skip) {
        if r.page > last_page {
            break;
        }
        // A smaller heading in the entry's heading font: a part of it
        // ("ADVANTAGES", a keyword line, a cost line).
        let part = matches!(anchor, Anchor::Heading { .. }) && !r.body && !r.font.white() && r.font.base() == first.font.base() && r.font.size < first.font.size - 0.6 && at_column_edge(r) && caps(&r.text());
        if i > start {
            match anchor {
                Anchor::RunIn => {
                    if is_run_in(r) || is_heading(r, body) {
                        break;
                    }
                }
                Anchor::Heading { .. } => {
                    let same = r.style() == first.style() && at_column_edge(r);
                    let higher = is_heading(r, body) && r.font.size > first.font.size + 0.6;
                    if same && !prose {
                        // Entries that share one description: the next
                        // heading before any text joins this entry.
                        out.push((r.text().trim().to_owned(), Brk::Para));
                        prev = Some(r);
                        continue;
                    }
                    // After a box's title, an item's entry does not go on
                    // into the box's parts.
                    if same || higher || (part && prose && item && titled) {
                        break;
                    }
                }
            }
        }
        if !r.body {
            if part && r.page <= first.page + 1 {
                out.push((r.text().trim().to_owned(), Brk::Para));
                prev = Some(r);
            } else if r.font.size >= body.1 * TITLE && caps(&r.text()) && !r.font.white() {
                titled = true;
            }
            continue;
        }
        let text = r.text();
        let brk = match prev {
            _ if is_bullet(&text.chars().take(1).collect::<String>()) => Brk::Line,
            None => Brk::Para,
            Some(p) if !p.body || new_paragraph(p, r) => Brk::Para,
            Some(_) => Brk::Cont,
        };
        if !(r.lead_bold().trim().ends_with(':') && text.trim().chars().count() < 50) {
            prose = true;
        }
        titled = false;
        out.push((text.trim_end().to_owned(), brk));
        prev = Some(r);
    }
    join(&out)
}

/// Whether row `r` starts a new paragraph after row `p` (an indent, a
/// gap, or a new column whose first line is indented).
fn new_paragraph(p: &Row, r: &Row) -> bool {
    let indent = r.left - r.col_left > 6.0 && r.left - r.col_left < 40.0;
    if p.col != r.col || p.page != r.page {
        return indent || is_run_in(r);
    }
    indent || r.top - p.top > p.height * 1.9 || is_run_in(r)
}

/// Marks a hyphen at a line end that [`finish`] decides on.
const BREAK: char = '\u{1}';

/// Rows to paragraphs: rows of a paragraph joined with spaces, paragraphs
/// with blank lines. A word broken at a line end ("sys-" + "tem") is
/// marked with [`BREAK`]: whether the hyphen belongs to the word ("top-"
/// + "mounted") is decided later, by how the books spell it elsewhere.
fn join(rows: &[(String, Brk)]) -> String {
    let mut out = String::new();
    for (text, brk) in rows {
        let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if t.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(&t);
            continue;
        }
        match brk {
            Brk::Para => {
                out.push_str("\n\n");
                out.push_str(&t);
            }
            Brk::Line => {
                out.push('\n');
                out.push_str(&t);
            }
            Brk::Cont => {
                if let Some(stem) = out.strip_suffix('-').or_else(|| out.strip_suffix('\u{ad}')) {
                    let prev = stem.chars().last();
                    let next = t.chars().next();
                    if prev.is_some_and(char::is_alphabetic) && next.is_some_and(char::is_lowercase) {
                        out.truncate(stem.len());
                        out.push(BREAK);
                    }
                } else if !out.ends_with(['/', '—']) {
                    // "weapon/" + "object", "anything—" + "it": no space.
                    out.push(' ');
                }
                out.push_str(&t);
            }
        }
    }
    out
}

/// How a row follows the one before.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Brk {
    /// Goes on in the same line of text.
    Cont,
    /// A new line (a list item).
    Line,
    /// A new paragraph.
    Para,
}

/// How often words appear in a book's text, to decide on hyphens at line
/// ends and to mend words that lost a ligature ("fi", "fl").
#[derive(Debug, Clone, Default)]
pub struct Vocab(std::collections::HashMap<String, u32>);

impl Vocab {
    /// Count the words of a page's lines (not the parts of a word broken
    /// at the line's end).
    pub fn add_page(&mut self, page: &Page) {
        for l in &page.lines {
            let text = l.text();
            let toks: Vec<&str> = text.split_whitespace().collect();
            for (i, t) in toks.iter().enumerate() {
                if i + 1 == toks.len() && t.ends_with(['-', '\u{ad}']) {
                    continue;
                }
                let w = word(t);
                if w.chars().count() >= 2 {
                    *self.0.entry(w).or_default() += 1;
                }
            }
        }
    }

    pub fn add(&mut self, other: &Vocab) {
        for (w, n) in &other.0 {
            *self.0.entry(w.clone()).or_default() += n;
        }
    }

    pub fn count(&self, w: &str) -> u32 {
        self.0.get(&w.to_lowercase()).copied().unwrap_or(0)
    }
}

/// A token as a word: lower case, without the punctuation around it.
fn word(t: &str) -> String {
    t.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// Settle the marks [`join`] left: keep a line-end hyphen where the books
/// spell the word with one ("self-contained"), else join the parts.
/// `vocab` is the book's words (more books are better).
pub fn finish(text: &str, vocab: &Vocab) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(BREAK) {
        let (before, after) = (&rest[..i], &rest[i + BREAK.len_utf8()..]);
        out.push_str(before);
        let b: String = before.chars().rev().take_while(|c| c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
        let a: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
        let joined = vocab.count(&format!("{b}{a}"));
        let hyphened = vocab.count(&format!("{b}-{a}"));
        let keep = if joined == 0 && hyphened == 0 { keeps_hyphen(&b, &a) } else { hyphened > joined };
        if joined == 0 && hyphened == 0 && matches!(a.to_lowercase().as_str(), "or" | "and" | "nor" | "to") && after[a.len()..].starts_with(' ') {
            // "contact- or inhalation-vectored": a hyphen left hanging.
            out.push_str("- ");
        } else if keep {
            out.push('-');
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Whether a book lost its "fi" and "fl" ligatures (its fonts map them
/// to the second letter: "signiicant", "loat"): many of its words are
/// unknown elsewhere but known with an `f` put back. `own` is the book's
/// words, `others` those of other books.
pub fn lost_ligatures(own: &Vocab, others: &Vocab) -> bool {
    let (mut broken, mut fine) = (0u32, 0u32);
    for (w, n) in &own.0 {
        if w.contains("fi") || w.contains("fl") {
            fine += n;
        } else if others.count(w) == 0 && mend(w, others).is_some() {
            broken += n;
        }
    }
    broken >= 5 && broken > fine
}

/// The word `w` with an `f` put back before an `i` or `l`, when other
/// books know it so and not without.
fn mend(w: &str, others: &Vocab) -> Option<String> {
    let chars: Vec<char> = w.chars().collect();
    let mut best: Option<(u32, String)> = None;
    for (i, c) in chars.iter().enumerate() {
        if *c != 'i' && *c != 'l' || (i > 0 && chars[i - 1] == 'f') {
            continue;
        }
        let cand: String = chars[..i].iter().chain(std::iter::once(&'f')).chain(chars[i..].iter()).collect();
        let n = others.count(&cand);
        if n >= 2 && best.as_ref().is_none_or(|(m, _)| n > *m) {
            best = Some((n, cand));
        }
    }
    best.map(|(_, w)| w)
}

/// Put back the `f`s a book without ligatures lost, word by word.
pub fn mend_ligatures(text: &str, own: &Vocab, others: &Vocab) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        let lower = word.to_lowercase();
        let fixed = (word.chars().count() >= 2 && others.count(&lower) == 0 && own.count(&lower) > 0).then(|| mend(&lower, others)).flatten();
        match fixed {
            Some(f) => {
                // Keep the case: capital first letter, or all capitals.
                if word.chars().all(|c| !c.is_lowercase()) {
                    out.push_str(&f.to_uppercase());
                } else if word.chars().next().is_some_and(char::is_uppercase) {
                    let mut cs = f.chars();
                    out.extend(cs.next().map(|c| c.to_ascii_uppercase()));
                    out.extend(cs);
                } else {
                    out.push_str(&f);
                }
            }
            None => out.push_str(word),
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_alphabetic() {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Whether a hyphen at a line end is part of the word, when the books do
/// not say: the word before it commonly starts a compound.
fn keeps_hyphen(before: &str, after: &str) -> bool {
    let b = before.to_lowercase();
    let a = after.to_lowercase();
    const FIRST: &[&str] = &["self", "non", "anti", "semi", "multi", "half", "full", "high", "low", "well", "built", "top", "single", "double", "triple", "two", "three", "four", "five", "short", "long", "cross", "counter", "quasi", "ultra", "hyper", "cyber", "smart", "skill", "mana", "spell", "drone", "street", "close", "wide", "light", "heavy", "medium", "first", "second", "third", "one", "user", "gun", "ground"];
    const AFTER: &[&str] = &["based", "like", "level", "mounted", "rated", "handed", "linked", "free", "only", "purpose", "known", "sized", "class", "grade", "aware", "powered", "edged", "trained", "guided", "bodied", "minded"];
    FIRST.contains(&b.as_str()) || (b.len() >= 3 && AFTER.contains(&a.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Invented pages: the layout of a two-column sourcebook, no book text.
    fn xml(pages: &[&str]) -> String {
        let mut s = String::from("<?xml version=\"1.0\"?>\n<pdf2xml>\n");
        for (i, body) in pages.iter().enumerate() {
            s.push_str(&format!("<page number=\"{}\" position=\"absolute\" top=\"0\" left=\"0\" height=\"1100\" width=\"900\">\n", 10 + i));
            if i == 0 {
                s.push_str("<fontspec id=\"0\" size=\"13\" family=\"AB+BodySerif\" color=\"#000000\"/>\n<fontspec id=\"1\" size=\"18\" family=\"AB+Display\" color=\"#7e0f12\"/>\n<fontspec id=\"2\" size=\"15\" family=\"AB+Display\" color=\"#000000\"/>\n<fontspec id=\"3\" size=\"12\" family=\"AB+Display\" color=\"#000000\"/>\n<fontspec id=\"4\" size=\"12\" family=\"AB+Narrow\" color=\"#ffffff\"/>\n<fontspec id=\"5\" size=\"14\" family=\"AB+Narrow\" color=\"#000000\"/>\n");
            }
            s.push_str(body);
            s.push_str("</page>\n");
        }
        s.push_str("</pdf2xml>\n");
        s
    }

    fn t(top: u32, left: u32, width: u32, font: u32, inner: &str) -> String {
        format!("<text top=\"{top}\" left=\"{left}\" width=\"{width}\" height=\"15\" font=\"{font}\">{inner}</text>\n")
    }

    /// Body text filler lines in a column (to make the body font win).
    fn filler(top: u32, left: u32, n: u32) -> String {
        (0..n).map(|i| t(top + i * 16, left, 330, 0, "lorem ipsum dolor sit amet consectetur adipiscing elit sed do")).collect()
    }

    fn gear_page() -> String {
        let mut p = String::new();
        p += &t(30, 40, 150, 4, "&gt;&gt; RUNNING HEAD &lt;&lt;");
        p += &t(100, 100, 200, 2, "WIDGETS");
        p += &t(130, 100, 330, 0, "Widgets are small devices of all kinds.");
        p += &t(146, 120, 310, 0, "<b>Glow Widget: </b>A widget that gives off a soft light and a qui-");
        p += &t(162, 100, 330, 0, "et hum. It runs on a self-");
        p += &t(178, 100, 330, 0, "contained battery.");
        p += &t(194, 120, 310, 0, "It comes in four colours.");
        // A caption on a picture, and a table row on a dark box.
        p += &t(220, 250, 100, 5, "<b>GLOW WIDGET</b>");
        p += &t(240, 110, 90, 4, "Glow Widget");
        p += &t(260, 120, 310, 0, "<b>Hum Widget: </b>A louder widget.");
        p += &filler(300, 100, 20);
        p += &t(980, 440, 20, 3, "88");
        // The right column: a section heading, then spells.
        p += &t(100, 460, 200, 1, "SPARK SPELLS");
        p += &t(130, 460, 330, 0, "Spark spells make sparks.");
        p += &t(160, 460, 150, 2, "SPARK BOLT");
        p += &t(180, 460, 150, 3, "(DIRECT)");
        p += &t(200, 460, 60, 0, "<b>Type: </b>P");
        p += &t(200, 560, 60, 0, "<b>Range: </b>LOS");
        p += &t(240, 460, 150, 2, "SPARK STORM");
        p += &t(260, 460, 150, 3, "(DIRECT, AREA)");
        p += &t(280, 460, 60, 0, "<b>Type: </b>P");
        p += &t(280, 560, 80, 0, "<b>Range: </b>LOS (A)");
        p += &t(300, 480, 310, 0, "These spells throw sparks at the tar-");
        p += &t(316, 460, 330, 0, "get. Spark Bolt hits one target.");
        p += &t(360, 460, 150, 2, "SPARK SHIELD");
        p += &t(380, 460, 330, 0, "A shield of sparks.");
        p += &filler(420, 460, 25);
        p
    }

    fn parse() -> Vec<Page> {
        parse_xml(&xml(&[&gear_page()]))
    }

    fn found(o: Outcome) -> String {
        match o {
            Outcome::Found(f) => f.text,
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn parses_poppler_xml() {
        let pages = parse();
        assert_eq!(pages.len(), 1);
        assert_eq!((pages[0].number, pages[0].width), (10, 900.0));
        let l = pages[0].lines.iter().find(|l| l.text().starts_with("Glow Widget: ")).unwrap();
        assert!(l.spans[0].bold && !l.spans[1].bold);
        assert_eq!(pages[0].lines[0].text(), ">> RUNNING HEAD <<");
        assert_eq!(unescape("a &amp; b &#8217; &#x2014; &bogus; &"), "a & b \u{2019} \u{2014} &bogus; &");
    }

    #[test]
    fn run_in_entries() {
        let text = found(extract(&parse(), 10, "Glow Widget"));
        assert_eq!(text, "Glow Widget: A widget that gives off a soft light and a quiet hum. It runs on a self-contained battery.\n\nIt comes in four colours.");
        // The paragraphs after it belong to it, up to the next heading.
        assert!(found(extract(&parse(), 10, "Hum Widget")).starts_with("Hum Widget: A louder widget.\n\nlorem ipsum"));
        assert_eq!(extract(&parse(), 10, "Missing Widget"), Outcome::NotFound);
    }

    #[test]
    fn heading_entries_and_shared_text() {
        let text = found(extract(&parse(), 10, "Spark Bolt"));
        assert_eq!(text, "SPARK BOLT\n\n(DIRECT)\n\nType: P Range: LOS\n\nSPARK STORM\n\n(DIRECT, AREA)\n\nType: P Range: LOS (A)\n\nThese spells throw sparks at the target. Spark Bolt hits one target.");
        let storm = found(extract(&parse(), 10, "Spark Storm"));
        assert!(storm.starts_with("SPARK STORM") && storm.ends_with("hits one target."), "{storm}");
        let shield = found(extract(&parse(), 10, "Spark Shield"));
        assert!(shield.starts_with("SPARK SHIELD\n\nA shield of sparks.\n\nlorem"), "{shield}");
    }

    #[test]
    fn hyphens_and_ligatures() {
        let page = |lines: &[&str]| Page { number: 1, width: 900.0, height: 1100.0, lines: lines.iter().map(|t| Line { top: 0.0, left: 0.0, width: 10.0, height: 10.0, font: Arc::new(Font { size: 13.0, family: "X".into(), color: "#000000".into() }), spans: vec![Span { text: (*t).into(), bold: false, italic: false }] }).collect() };
        let mut v = Vocab::default();
        v.add_page(&page(&["a blink-proof wodget and a wodget", "the blink-", "proof one, a flonk, a flonk, the fizzle fizzle"]));
        assert_eq!(v.count("blink-proof"), 1, "not the broken one at the line end");
        assert_eq!(finish("a blink\u{1}proof wod\u{1}get, a top\u{1}mounted rail", &v), "a blink-proof wodget, a top-mounted rail");
        assert_eq!(finish("wet\u{1}or dry", &v), "wet- or dry", "a hanging hyphen");
        let mut own = Vocab::default();
        own.add_page(&page(&["the lonk and the izzle", "Izzle LONK izzle lonk lonk izzle"]));
        assert!(lost_ligatures(&own, &v));
        assert!(!lost_ligatures(&v, &own));
        assert_eq!(mend_ligatures("The lonk, an Izzle; LONK.", &own, &v), "The flonk, an Fizzle; FLONK.");
    }

    #[test]
    fn names() {
        let w = words;
        assert_eq!(name_variants("Ares Predator V"), vec![w("ares predator v")]);
        assert_eq!(name_variants("Metagenic Improvement (Body)"), vec![w("metagenic improvement body"), w("metagenic improvement")]);
        assert_eq!(name_variants("Grenade: Flash-Bang"), vec![w("grenade flash bang"), w("flash bang")]);
        assert_eq!(words("The Chemical Glands of Ares"), vec!["chemical", "gland", "ares"]);
        let v = name_variants("Glow Widget Mk2 (Small)");
        assert_eq!(score("GLOW WIDGETS", &v, false), Some((2, 2)), "a plural and the model's start");
        assert_eq!(score("The Glow Widget Mk2:", &v, true), Some((3, 3)));
        assert_eq!(score("Widget Mk2", &v, false), Some((1, 2)));
        assert_eq!(score("Widget Mk2", &v, true), None, "run-ins need the name's start");
        assert_eq!(score("Glow", &v, false), Some((2, 1)));
        assert_eq!(score("GADGET: GLOW-WIDGET MK2", &v, false), Some((3, 3)), "a kind before the name, words joined");
        assert_eq!(score("Glow Widgets Mk2", &name_variants("Glow Widgetz Mk2"), false), None, "short words must match");
        assert_eq!(score("Glowing Wodgetry", &name_variants("Glowing Wodgetty"), false), Some((3, 2)), "a typo in a long word");
        assert_eq!(score("Glow Mk2:", &v, true), None);
        assert_eq!(score("Glow Widget Small Mk2", &v, true), None);
        assert_eq!(score("Glow Widget Small:", &name_variants("Glow Mega Widget Small"), true), Some((1, 3)), "one word left out");
        assert_eq!(score("Gl", &v, false), None, "too short to be a maker");
        assert!(keeps_hyphen("self", "contained"));
        assert!(!keeps_hyphen("qui", "et"));
        assert!(!keeps_hyphen("weap", "on"));
    }
}

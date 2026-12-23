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

/// The bookmarks of a PDF from `pdftohtml -xml` output (it gives them
/// whatever pages are read): each title with its PDF page, in order.
pub fn parse_outline(xml: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<item ") {
        rest = &rest[i + 6..];
        let (Some(end), Some(close)) = (rest.find('>'), rest.find("</item>")) else { break };
        if end < close {
            if let Some(page) = attr(&rest[..end], "page").and_then(|v| v.parse().ok()) {
                out.push((page, unescape(rest[end + 1..close].trim())));
            }
        }
        rest = &rest[close..];
    }
    out
}

/// The pages of the bookmarks named `name` (the same words) within six
/// pages of `page`, nearest first: where a rule is when the rule list's
/// page is off.
pub fn outline_pages(outline: &[(u32, String)], page: u32, name: &str) -> Vec<u32> {
    let variants = name_variants(name);
    let mut out: Vec<u32> = outline.iter().filter(|(p, t)| p.abs_diff(page) <= 6 && score(t, &variants, false).is_some_and(|s| s.0 == 3)).map(|(p, _)| *p).collect();
    out.sort_by_key(|p| p.abs_diff(page));
    out.dedup();
    out
}

/// The page of the only bookmark in the book that is the very name, if
/// there is one: where a rule is when its listed page is far off.
pub fn outline_only(outline: &[(u32, String)], name: &str) -> Option<u32> {
    let variants = name_variants(name);
    let mut it = outline.iter().filter(|(_, t)| words(t) == variants[0]).map(|(p, _)| *p);
    match (it.next(), it.next()) {
        (Some(p), None) => Some(p),
        _ => None,
    }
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

/// XML text with its entities written out ("&amp;" → "&").
pub fn unescape_text(s: &str) -> String {
    unescape(s)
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
    /// Spans the columns of a page that has more than one.
    wide: bool,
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
    // (Text in the body's family a size or so off counts: a box set
    // larger has columns of its own.)
    let near_body = |l: &Line| l.font.base() == body.0 && (l.font.size - body.1).abs() <= 1.6 && !l.font.white();
    let mut lefts: Vec<f32> = lines.iter().filter(|l| (is_body(l) || near_body(l)) && l.width > w * 0.15).map(|l| l.left).collect();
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
    let edge_of = |l: &Line| {
        let x = l.left + 4.0;
        edges.iter().rposition(|&e| x >= e - w * 0.03).unwrap_or(0)
    };
    // Edges close together are one column (a narrow part beside a
    // picture, then the full width below): read it top to bottom.
    let mut group = vec![0usize; edges.len()];
    for i in 1..edges.len() {
        group[i] = group[i - 1] + usize::from(edges[i] - edges[i - 1] >= w * 0.2);
    }
    // A line far right of its column's edge, with no edge of its own and
    // text beside it on its left (a column with only a few lines on this
    // page, beside a box), is read as a column of its own after it.
    let far = |l: &Line| {
        l.left - edges[edge_of(l)] > w * 0.3
            && (is_body(l) || near_body(l))
            && lines.iter().any(|m| (m.top - l.top).abs() < l.height && l.left - m.right() > w * 0.04 && l.left - m.left > w * 0.25 && (is_body(m) || near_body(m)))
            // (Several lines start there: not a line broken at a glyph.)
            && lines.iter().filter(|m| (m.left - l.left).abs() < 4.0 && (is_body(m) || near_body(m))).count() >= 2
    };
    let col_of = |l: &Line| if far(l) { 8 + group[edge_of(l)] } else { group[edge_of(l)] };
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
    // An italic word set smaller sits a few points lower than its line:
    // it is read in its place on that line, left to right.
    for i in 1..keyed.len() {
        let (prev, cur) = (keyed[i - 1], keyed[i]);
        let small_italic = cur.1.height <= prev.1.height && cur.1.spans.iter().all(|s| s.italic || s.text.trim().is_empty()) && !caps(&cur.1.text());
        if small_italic && prev.0 .0 == cur.0 .0 && prev.0 .1 == cur.0 .1 && cur.0 .2 > prev.0 .2 && (cur.1.top - prev.1.top) < cur.1.height.min(prev.1.height) * 0.5 {
            keyed[i].0 .2 = prev.0 .2;
        }
    }
    keyed.sort_by_key(|(k, _)| *k);
    // Join lines on the same row of the same column.
    let mut out: Vec<Row> = Vec::new();
    for ((band, col, ..), l) in keyed {
        let col_left = if full(l) { edges[0] } else if far(l) { l.left } else { edges[edge_of(l)] };
        let col = band * 16 + col;
        if let Some(r) = out.last_mut() {
            // (Not body text and a box beside it.)
            // (Not a heading and another font's text across a wide gap, nor
            // a dark box's light text and the page's: a heading beside a
            // box.)
            let apart = (l.left - r.right >= l.height.max(r.height) * 3.0 && (r.font.base() != l.font.base() || (r.font.size - l.font.size).abs() > 0.6)) || r.font.white() != l.font.white();
            // A word or two in another font inside a body line (an italic
            // term set a size smaller) is part of the line.
            let inline = r.body && !is_body(l) && !l.font.white() && (l.font.size - body.1).abs() <= 2.0 && l.left - r.right < r.height && l.width < w * 0.25 && l.spans.iter().all(|s| s.italic || s.text.trim().is_empty()) && !caps(&l.text());
            // A label a size larger in the body's family before a body
            // value ("Point Cost: 2") is one line with it.
            let label = !r.body && is_body(l) && !r.font.white() && r.font.base() == body.0 && (r.font.size - body.1).abs() <= 1.1 && !caps(&r.text()) && l.left - r.right < r.height * 1.5;
            if r.col == col && (r.top - l.top).abs() < l.height.min(r.height) * 0.5 && l.left >= r.right - 2.0 && !apart && (r.body == is_body(l) || inline || label) {
                let gap = l.left - r.right;
                let ends_space = r.spans.last().is_some_and(|s| s.text.ends_with(' '));
                // (No space before a comma or full stop set on its own.)
                let punct = l.spans.first().is_some_and(|s| s.text.starts_with([',', '.', ';', ':', ')']));
                if gap > 1.5 && !ends_space && !punct && !l.spans.first().is_some_and(|s| s.text.starts_with(' ')) {
                    r.spans.push(Span { text: " ".into(), bold: false, italic: false });
                }
                r.spans.extend(l.spans.iter().cloned());
                r.right = l.right();
                r.body = (r.body && (is_body(l) || inline)) || label;
                continue;
            }
        }
        out.push(Row { page: page.number, col, top: l.top, left: l.left, right: l.right(), height: l.height, font: l.font.clone(), spans: l.spans.clone(), body: is_body(l), col_left, page_h: h, wide: full(l) });
    }
    out
}

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// A name as words: lower case, letters and digits, without articles,
/// and a plural `s` dropped ("Glow Widgets" = "glow widget").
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

/// Looser forms of a data record's name, for when nothing is printed
/// under its [`name_variants`]: only the very words count for these.
/// Each part of "Kind, Name", "Kind: Name" and "Kind - Name", the two the
/// other way round, and the name less its number ("Widget Mk III").
pub fn loose_names(name: &str) -> Vec<Vec<String>> {
    let mut v: Vec<Vec<String>> = Vec::new();
    let known = name_variants(name);
    let mut add = |w: Vec<String>| {
        if w.concat().chars().count() >= 4 && !v.contains(&w) && !known.contains(&w) {
            v.push(w);
        }
    };
    let bare = strip_brackets(name);
    let numberless = |s: &str| {
        let mut w = words(s);
        while w.len() > 1 && w.last().is_some_and(|l| matches!(l.as_str(), "i" | "ii" | "iii" | "iv" | "v" | "vi" | "mk") || l.chars().all(|c| c.is_ascii_digit())) {
            w.pop();
        }
        w
    };
    for sep in [": ", " - ", ", "] {
        if let Some((kind, own)) = bare.split_once(sep) {
            add(words(own));
            add([words(own), words(kind)].concat());
            // ("Kind: Name, Size": the name alone.)
            add(words(own.split(',').next().unwrap_or(own)));
            // (Not one common word: "Ammo", "Grenade".)
            if sep == ", " || !matches!(kind.to_lowercase().as_str(), "ammo" | "grenade" | "minigrenade" | "gear" | "modification") {
                add(words(kind));
            }
        }
    }
    add(numberless(&bare));
    v
}

/// The name less its maker's one or two words ("Acme Glow Widget" →
/// "Glow Widget"), for goods.
fn makerless(name: &str) -> Vec<Vec<String>> {
    let w = words(strip_brackets(name).split(',').next().unwrap_or_default());
    (1..=2).filter(|n| w.len() >= 2 * *n).map(|n| w[n..].to_vec()).filter(|r| r.concat().chars().count() >= 6 && !r[0].chars().all(|c| c.is_ascii_digit())).collect()
}

/// The words of the name's last `(...)`.
fn in_brackets(s: &str) -> Vec<String> {
    s.rsplit_once('(').and_then(|(_, r)| r.split_once(')')).map(|(i, _)| words(i)).unwrap_or_default()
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
/// Level 3: the same words. 2: the heading is the name's start ("Glow
/// Widget" for "Glow Widget Mk2", a maker's section for its models), or
/// the name and one or two more words ("Glow Widget Lamps"). 1: two or
/// more of the name's words in a row ("Widget Lamp" for "Glow Widget
/// Lamp"; headings only, not run-ins), or the name less one word, of
/// three or more ("Big Glow Lamp" for "Big Glow Widget Lamp").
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

/// A heading that names several actions ("THROW PIE, CAKE, TART",
/// "LIFT UP/SET DOWN WIDGET"): one of its parts is the name, the
/// heading's first word also standing for the parts that lack it (the
/// name "Throw Cake" is the part "CAKE" of "THROW …").
/// Scored as a heading that is the name's start (level 2).
fn score_list(heading: &str, variants: &[Vec<String>]) -> Option<(u8, usize)> {
    // The same words in another order ("EJECT WIDGET CLIP" for "Eject
    // Clip (Widget)").
    let mut hw = words(heading);
    hw.sort();
    for v in variants.iter().filter(|v| v.len() >= 2) {
        let mut vw = v.clone();
        vw.sort();
        if vw == hw {
            return Some((3, v.len()));
        }
    }
    let t = strip_brackets(heading.trim().trim_end_matches([':', '.']));
    let lower = t.to_lowercase();
    let parts: Vec<Vec<String>> = lower.split([',', '/']).flat_map(|p| p.split(" or ")).map(words).filter(|w| !w.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    let lead = parts[0].first()?.clone();
    for v in variants {
        let rest: &[String] = if v.first() == Some(&lead) { &v[1..] } else { v };
        if parts.iter().any(|p| same_words(p, v) || (!rest.is_empty() && rest.len() < v.len() && (same_words(p, rest) || p.first() == Some(&lead) && same_words(&p[1..], rest)))) {
            return Some((2, v.len()));
        }
    }
    None
}

/// Word lists that are the same, allowing one wrong letter in long
/// words (a typo in the book: "Wodgetry" for "Widgetry").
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
    /// Where the text goes on in another column or page: the end of the
    /// text before and the start of the text after (for checking).
    pub jumps: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Anchor {
    /// "Name: text" at the start of a paragraph.
    RunIn,
    /// A heading line of its own; `lines` rows long (for a rule, rows of
    /// a box beside it may be among them: the heading is its own style's).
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
    extract_kind(pages, page, name, &[], body)
}

/// The words a record's kind adds to its name in a heading ("mentor"
/// for a mentor spirit), by data file.
pub fn kind_words(file: &str) -> &'static [&'static str] {
    match file {
        // (A tradition's boxed rules are the tradition's own.)
        "mentors.xml" => &["mentor"],
        _ => &[],
    }
}

/// [`extract_with`] for a record of a kind (see [`kind_words`]): when
/// the page also has the name with its kind's word ("X MENTOR SPIRIT",
/// in a box) and the heading found has not, the heading is another
/// thing of that name, and nothing is returned.
pub fn extract_kind(pages: &[Page], page: u32, name: &str, kind: &[&str], body: &(String, f32)) -> Outcome {
    extract_in(pages, page, name, kind, body, None, 0.0, None)
}

/// The entry of a rule or an action of the game data (see
/// [`super::import::RULES`]): like an item's, with three differences.
/// - The rule lists' pages can be off by two, so pages up to two either
///   side are tried (nearest first).
/// - A heading may name several actions at once ("FIRE A, B OR C").
/// - A section's entry is its own text and then its sub-sections'
///   titles as a list, not the whole section (the sub-sections are
///   entries of their own). It may run to [`RULE_PAGES_AFTER`] pages;
///   one that would go on past them is not returned.
///
/// `hints` are pages to try first (see [`outline_pages`]).
pub fn extract_rule(pages: &[Page], page: u32, name: &str, body: &(String, f32), hints: &[u32]) -> Outcome {
    match extract_in(pages, page, name, &[], body, Some(hints), body.1 * SECTION, None) {
        // A long section: its own text and the titles of its parts.
        Outcome::Found(f) if f.text.chars().count() > RULE_LONG => extract_in(pages, page, name, &[], body, Some(hints), 0.0, None),
        o => o,
    }
}

/// A rule's entry longer than this (in characters, about a page) lists
/// its parts instead of holding them.
const RULE_LONG: usize = 6000;

/// How many pages after its first a rule's entry may run on to.
pub const RULE_PAGES_AFTER: u32 = 12;

/// How many pages after its first a rule's list of sub-sections may run.
pub const RULE_LIST_PAGES: u32 = 24;

/// How many pages before its listed page a rule's entry may start.
pub const RULE_PAGES_BEFORE: u32 = 6;

/// `rule`: the pages to try first for a rule (else an item). `list`: a
/// rule's headings of this size or more below its own are listed, not
/// taken in.
/// `loose`: only these names, each word for word.
#[allow(clippy::too_many_arguments)]
fn extract_in(pages: &[Page], page: u32, name: &str, kind: &[&str], body: &(String, f32), rule: Option<&[u32]>, list: f32, loose: Option<&[Vec<String>]>) -> Outcome {
    let body = body.clone();
    let mut all: Vec<Row> = Vec::new();
    let mut ordered: Vec<&Page> = pages.iter().collect();
    ordered.sort_by_key(|p| p.number);
    for p in ordered {
        all.extend(rows(p, &body));
    }
    // Rules: text a point smaller in the body's family is body text too
    // (a chapter's small print).
    if rule.is_some() {
        for r in all.iter_mut().filter(|r| !r.body && !r.font.white() && r.font.base() == body.0 && (r.font.size - body.1).abs() <= 1.1 && !caps(&r.text())) {
            r.body = true;
        }
    }
    let mut variants = loose.map_or_else(|| name_variants(name), <[_]>::to_vec);
    // An action's type after its name ("Fire Full-Auto Simple").
    if rule.is_some() {
        for v in variants.clone() {
            if v.len() > 2 && matches!(v.last().map(String::as_str), Some("simple" | "complex" | "free" | "interrupt")) {
                let short = v[..v.len() - 1].to_vec();
                if !variants.contains(&short) {
                    variants.push(short);
                }
            }
        }
    }
    let heads = heading_family(&all, &body);
    let kind_prefix = name.split_once(':').map(|(k, _)| words(k)).filter(|k| !k.is_empty());
    // The record's page first, then the page after and before. A
    // heading with no text after it (a stat box's title) is no entry.
    // Rules: up to four pages off, but past two only under the very name.
    let near: &[i64] = if rule.is_some() { &[0, 1, -1, 2, -2, 3, -3, 4, -4] } else { &[0, 1, -1] };
    let mut tries: Vec<u32> = rule.unwrap_or_default().to_vec();
    let hinted = tries.len();
    for p in near.iter().filter_map(|d| u32::try_from(i64::from(page) + d).ok()) {
        if !tries.contains(&p) {
            tries.push(p);
        }
    }
    for (n, p) in tries.into_iter().enumerate() {
        // A hinted page (where the rules before were, a bookmark) or one
        // more than two pages off takes only the very name.
        let far = n < hinted || p.abs_diff(page) > 2 || loose.is_some();
        match anchor(&all, p, &variants, &body, rule.is_some()) {
            Some(Ok((i, a))) if far && !names_exactly(&all, i, a, &variants) => {}
            Some(Err(())) if far => {}
            Some(Ok((i, a))) => {
                if !kind.is_empty() && other_kind(&all, i, a, &variants, kind) {
                    return Outcome::Ambiguous;
                }
                if let Some((text, jumps)) = collect(&all, i, a, &body, heads.as_deref(), rule.map(|_| list)) {
                    // "Ammo: Gauss" under the heading "AMMO" is that kind's
                    // section: a maker's section names its models, but a
                    // section of other entries (headings of their own) is
                    // not this one's.
                    let parts = text.split("\n\n").skip(1).filter(|p| p.chars().count() < 60 && caps(p)).count();
                    if parts >= 2 && kind_prefix.as_ref().is_some_and(|k| words(&anchor_text(&all, i, a)) == *k) {
                        continue;
                    }
                    return Outcome::Found(Found { text, page: p, jumps });
                }
            }
            Some(Err(())) => return Outcome::Ambiguous,
            None => {}
        }
    }
    Outcome::NotFound
}

// ---------------------------------------------------------------------------
// Boxes, and looser names
// ---------------------------------------------------------------------------

/// A record with neither a heading nor a table row of its name: a titled
/// box about it, then the same under looser forms of its name
/// ([`loose_names`], and for `goods` the name less its maker), each word
/// for word.
pub fn last_resort(pages: &[Page], page: u32, name: &str, goods: bool, kind: &[&str], body: &(String, f32)) -> Option<Found> {
    if let Some(f) = boxed(pages, page, &name_variants(name), kind) {
        return Some(f);
    }
    // (A looser name's whole chapter is not about this record.)
    let short = |f: &Found| f.text.chars().count() <= 5000;
    let mut tries = vec![loose_names(name)];
    if goods {
        tries.push(makerless(name));
    }
    for names in tries.iter().filter(|n| !n.is_empty()) {
        if let Outcome::Found(f) = extract_in(pages, page, name, kind, body, None, 0.0, Some(names)) {
            if short(&f) {
                return Some(f);
            }
        }
        if let Some(f) = boxed(pages, page, names, kind).filter(short) {
            return Some(f);
        }
        let around: Vec<Page> = pages.iter().filter(|p| p.number + 2 >= page && p.number <= page + 1).cloned().collect();
        if let Some(text) = table_row_of(&around, page, name, names, body) {
            return Some(Found { text, page, jumps: Vec::new() });
        }
    }
    None
}

/// The text of a box titled with one of `names`, word for word: a line or
/// two in another font than the text right under it. Boxes stand outside
/// the page's columns (a dark panel, a banner over the page), so this
/// goes by where the lines are. Two such boxes on a page: none.
fn boxed(pages: &[Page], page: u32, names: &[Vec<String>], kind: &[&str]) -> Option<Found> {
    let same = |a: &Line, b: &Line| a.font.base() == b.font.base() && (a.font.size - b.font.size).abs() <= 0.6;
    for p in [page, page + 1, page.saturating_sub(1)] {
        let Some(pg) = pages.iter().find(|q| q.number == p) else { continue };
        let (w, h) = (pg.width.max(1.0), pg.height.max(1.0));
        let mut ls: Vec<&Line> = pg.lines.iter().filter(|l| l.top > h * 0.03 && l.top + l.height < h * 0.96 && !l.text().trim().is_empty()).collect();
        ls.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left)));
        let mut found: Vec<(f32, String)> = Vec::new();
        for (i, l) in ls.iter().enumerate() {
            // The title: this line, or it and the one under it.
            let next = ls[i + 1..].iter().find(|n| same(l, n) && n.top > l.top + 2.0 && n.top - l.top < l.height * 1.8 && n.left < l.right() && n.right() > l.left);
            let own = l.text();
            let two = next.map(|n| format!("{} {}", own.trim(), n.text().trim()));
            let hit = |t: &str| names.iter().any(|n| words(t) == *n || words(&strip_brackets(t)) == *n);
            let (title, last) = match (two.filter(|t| hit(t)), next) {
                (Some(t), Some(n)) => (t, *n),
                _ if hit(&own) => (own.trim().to_owned(), *l),
                _ => continue,
            };
            // Its kind's own title elsewhere ("RACCOON MENTOR"): that one.
            if !kind.is_empty() && !words(&title).iter().any(|x| kind.contains(&x.as_str())) && ls.iter().any(|o| {
                let t = words(&o.text());
                t.iter().any(|x| kind.contains(&x.as_str())) && names.iter().any(|n| t.starts_with(n))
            }) {
                continue;
            }
            // The first line of text: under it (past a line in capitals,
            // like "(LIGHT PISTOL)"), in another font or a smaller size.
            let text_line = |t: &&&Line| !same(t, l) && t.left < l.left + 60.0 && t.font.size <= l.font.size + 0.1 && !caps(&t.text()) && t.width > w * 0.14 && t.left < last.right() + 40.0 && t.right() > last.left && t.text().chars().filter(|c| c.is_alphabetic()).count() > 12;
            let Some(first) = ls.iter().filter(|t| t.top > last.top + 2.0 && t.top - last.top < last.height.max(12.0) * 3.6).find(text_line) else { continue };
            // (Nothing else titled between them.)
            if ls.iter().any(|t| t.top > last.top + 2.0 && t.top < first.top - 2.0 && same(t, l) && t.left < first.right() && t.right() > first.left) {
                continue;
            }
            let start = first.text();
            if start.trim_start().starts_with(char::is_lowercase) {
                continue;
            }
            // Its lines: the text's font, at its left edge.
            let mut lines: Vec<&Line> = Vec::new();
            for t in ls.iter().filter(|t| t.top >= first.top - 2.0) {
                let across = t.left < first.right() && t.right() > first.left;
                let end = lines.last().map_or(first.top, |x| x.top);
                if t.top - end > first.height.max(10.0) * 2.6 {
                    break;
                }
                // The next title.
                if across && t.top > first.top + 2.0 && (same(t, l) || t.font.size > first.font.size + 0.6 && caps(&t.text())) && (t.left - l.left).abs() < w * 0.2 {
                    break;
                }
                let inline = lines.last().is_some_and(|x| (x.top - t.top).abs() < 4.0 && t.left >= x.right() - 3.0 && t.left - x.right() < 14.0);
                if same(t, first) && t.font.white() == first.font.white() && ((t.left - first.left).abs() <= 32.0 || inline) {
                    lines.push(t);
                }
            }
            let edge = lines.iter().map(|x| x.left).fold(f32::MAX, f32::min);
            let mut text = title;
            let mut prev: Option<&Line> = None;
            for x in lines {
                let line = x.text().split_whitespace().collect::<Vec<_>>().join(" ");
                let bullet = line.starts_with(['•', '●', '▪', '■']);
                let listed = text.rsplit("\n\n").next().is_some_and(|p| p.starts_with(['•', '●', '▪', '■']));
                let para = bullet && !text.ends_with(['•', '●', '▪', '■']) || !listed && prev.is_none_or(|q| x.top - q.top > q.height * 1.45 && x.top - q.top > 18.0 || (x.left - edge > 8.0 && (q.left - edge) < 8.0 && x.top - q.top > 4.0));
                if para {
                    text.push_str("\n\n");
                } else if let Some(stem) = text.strip_suffix('-').filter(|_| line.starts_with(char::is_lowercase)) {
                    text.truncate(stem.len());
                    text.push(BREAK);
                } else {
                    text.push(' ');
                }
                text.push_str(&line);
                prev = Some(x);
            }
            let said: usize = text.chars().filter(|c| c.is_alphabetic()).count();
            // (Not one that stops in the middle: the rest is elsewhere.)
            let end = text.rsplit("\n\n").next().unwrap_or_default();
            let cut_off = end.len() > 60 && !end.contains(':') && end.trim_end().ends_with(char::is_alphanumeric) && end.split_whitespace().last().is_some_and(|w| w.starts_with(char::is_lowercase));
            if said >= 50 && !cut_off && !text.trim_end().ends_with(['-', ',', '—', '–']) {
                found.push((l.font.size, text));
            }
        }
        // The largest title (a banner, not a table's title under it).
        let top = found.iter().map(|f| f.0).fold(0.0, f32::max);
        found.retain(|f| f.0 > top - 0.6);
        found.dedup_by(|a, b| a.1 == b.1);
        match found.len() {
            0 => continue,
            1 => return found.pop().map(|(_, text)| Found { text, page: p, jumps: Vec::new() }),
            _ => return None,
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

/// A record found only as a row of a table: the text of its entry is the
/// opening text of the section the table is in, the table's title, its
/// header and the record's row (cells split by tabs).
///
/// The row's item cell names the record: the same words, or one of the
/// things it lists ("Good hats/socks" is "Good Socks", "Red or blue widget"
/// is "Blue Widget"). More than one row naming it equally well: none.
pub fn table_row(pages: &[Page], page: u32, name: &str, body: &(String, f32)) -> Option<String> {
    table_row_of(pages, page, name, &name_variants(name), body)
}

fn table_row_of(pages: &[Page], page: u32, name: &str, variants: &[Vec<String>], body: &(String, f32)) -> Option<String> {
    let mut ordered: Vec<&Page> = pages.iter().collect();
    ordered.sort_by_key(|p| p.number);
    for p in [page, page + 1, page.saturating_sub(1)] {
        let Some(pg) = ordered.iter().find(|q| q.number == p) else { continue };
        let lines = table_lines(pg, body);
        // (rank: 2 the whole name, 1 its words less brackets; row index)
        let mut hits: Vec<(u8, usize)> = Vec::new();
        for (i, row) in lines.iter().enumerate() {
            if row.len() < 2 {
                continue;
            }
            // (A row in capitals is a sub-heading of the table.)
            // ("Widget (Cheap)" is not the row "Widget (good)".)
            let other = |c: &str| {
                let (a, b) = (in_brackets(name), in_brackets(c));
                !a.is_empty() && !b.is_empty() && a != b && ![&a, &b].iter().any(|w| w.iter().any(|x| x == "rating" || x == "per" || x.chars().all(|c| c.is_ascii_digit())))
            };
            let best = row.iter().filter(|c| !caps(&c.text()) && !other(&c.text())).flat_map(|c| cell_names(&c.text())).filter_map(|n| variants.iter().position(|v| same_words(&n, v))).min();
            if let Some(v) = best {
                hits.push((if v == 0 { 2 } else { 1 }, i));
            }
        }
        // (Not on this page: the ones beside it.)
        let Some(top) = hits.iter().map(|h| h.0).max() else { continue };
        let best: Vec<usize> = hits.iter().filter(|h| h.0 == top).map(|h| h.1).collect();
        let [at] = best.as_slice() else { return None };
        let at = *at;
        // The header: the nearest row above of capitals only.
        // The cell that names it, and the table's header: the nearest row
        // above of capitals over it (two tables may stand side by side).
        let named = lines[at].iter().find(|c| cell_names(&c.text()).iter().any(|n| variants.iter().any(|v| same_words(n, v)))).map_or(0.0, |c| c.left);
        let over = |r: &Vec<&Line>| r.first().is_some_and(|f| f.left <= named + 6.0) && r.last().is_some_and(|l| l.right() + 6.0 >= named);
        let header = lines[..at].iter().rposition(|r| r.len() >= 2 && r.iter().all(|c| caps(&c.text())) && over(r));
        // The table's width: its header's (else the whole row); half the
        // page when two titles stand side by side over one header row.
        let (mut from, mut to) = header.map_or((f32::MIN, f32::MAX), |h| (lines[h][0].left - 12.0, lines[h].last().map_or(f32::MAX, |l| l.right() + 40.0)));
        let mid = pg.width / 2.0;
        let cell_size = lines[at][0].font.size;
        let two = header.is_some_and(|h| lines[..h].iter().rev().take(4).any(|r| r.len() >= 2 && r.iter().all(|c| c.font.size > cell_size + 2.0) && r.iter().any(|c| c.left < mid) && r.iter().any(|c| c.left >= mid)));
        if two {
            if named < mid {
                to = to.min(mid);
            } else {
                from = from.max(mid);
            }
        }
        // Two tables under one header row: a column name comes again
        // ("NAME SIZE COST WIDGET SIZE …"); the second starts at the
        // column before the first repeat.
        if let Some(h) = header {
            let names: Vec<String> = lines[h].iter().map(|c| c.text().trim().to_lowercase()).collect();
            if let Some(k) = (1..names.len()).find(|&k| names[..k].contains(&names[k])).filter(|&k| k >= 2) {
                let split = lines[h][k - 1].left - 6.0;
                if named < split {
                    to = to.min(split);
                } else {
                    from = from.max(split);
                }
            }
        }
        let keep = |c: &&&Line| c.left >= from && c.left <= to;
        let mut out = String::new();
        // The table's title: one line above the header, larger than its cells.
        let title = header.and_then(|h| lines[..h].iter().rev().take(4).find_map(|r| r.iter().find(|c| c.font.size > cell_size + 2.0 && c.left >= from - 50.0 && c.left <= to).filter(|_| r.iter().all(|c| c.font.size > cell_size + 2.0))).filter(|t| {
            // (Not a heading with its own text between it and the table.)
            let under = lines[h][0].top;
            pg.lines.iter().filter(|l| l.font.base() == body.0 && (l.font.size - body.1).abs() <= 0.6 && l.top > t.top + 4.0 && l.top < under && l.left < t.right() + 60.0 && l.right() > t.left).count() < 2
        }).map(|c| c.text().trim().to_owned()));
        // The opening text of the section the table is in, when the table
        // is about it (a word of its heading in the table's title).
        let about = |intro: &String| title.as_ref().is_some_and(|t| {
            let tw = words(t);
            intro.split("\n\n").next().is_some_and(|h| words(h).iter().any(|w| w.len() > 3 && tw.contains(w)))
        });
        if let Some(intro) = section_intro(&ordered, pg.number, title.as_deref().or(header.map(|h| lines[h][0].text()).as_deref()), body).filter(about) {
            out.push_str(&intro);
            out.push_str("\n\n");
        }
        if let Some(t) = title {
            out.push_str(&t);
            out.push_str("\n\n");
        }
        // The header and the row column by column: a name the book set
        // over two columns ("PROGRAMS AVAIL") is split over them, and
        // values under one name that holds a single word are one cell.
        let row: Vec<&&Line> = lines[at].iter().filter(keep).collect();
        let mut values: Vec<String> = row.iter().map(|c| c.text().trim().to_owned()).collect();
        if let Some(h) = header {
            let mut names: Vec<String> = Vec::new();
            let mut joined: Vec<String> = Vec::new();
            let mut taken = 0;
            for hc in lines[h].iter().filter(keep) {
                // The row's cells from here that start under this name.
                let under: Vec<&&&Line> = row[taken..].iter().take_while(|c| c.left <= hc.right() + 2.0).collect();
                // (Cells before it with no name of their own.)
                let lead = under.iter().take_while(|c| c.right() < hc.left - 8.0).count();
                for c in &under[..lead] {
                    names.push(String::new());
                    joined.push(c.text().trim().to_owned());
                }
                let under = &under[lead..];
                taken += lead + under.len();
                let text = hc.text();
                let ws: Vec<&str> = text.split_whitespace().collect();
                match under.len() {
                    0 => {
                        names.push(text.trim().to_owned());
                        joined.push(String::new());
                    }
                    1 => {
                        names.push(text.trim().to_owned());
                        joined.push(under[0].text().trim().to_owned());
                    }
                    n if ws.len() >= n => {
                        names.extend(ws[..n - 1].iter().map(|w| (*w).to_owned()));
                        names.push(ws[n - 1..].join(" "));
                        joined.extend(under.iter().map(|c| c.text().trim().to_owned()));
                    }
                    _ => {
                        names.push(text.trim().to_owned());
                        joined.push(under.iter().map(|c| c.text().trim().to_owned()).collect::<Vec<_>>().join(" "));
                    }
                }
            }
            for c in &row[taken..] {
                names.push(String::new());
                joined.push(c.text().trim().to_owned());
            }
            out.push_str(&names.join("\t"));
            out.push('\n');
            values = joined;
        }
        out.push_str(&values.join("\t"));
        return Some(out);
    }
    None
}

/// The lines of a page that are not body text nor page furniture, as
/// table rows: lines at one height together, left to right.
fn table_lines<'a>(page: &'a Page, body: &(String, f32)) -> Vec<Vec<&'a Line>> {
    let h = page.height.max(1.0);
    let mut ls: Vec<&Line> = page
        .lines
        .iter()
        .filter(|l| l.top > h * 0.025 && l.top + l.height < h * 0.97)
        .filter(|l| !(l.font.base() == body.0 && (l.font.size - body.1).abs() <= 0.6))
        .collect();
    ls.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left)));
    let mut rows: Vec<Vec<&Line>> = Vec::new();
    for l in ls {
        match rows.last_mut() {
            Some(r) if (r[0].top - l.top).abs() <= 3.0 && r[0].font.base() == l.font.base() => r.push(l),
            _ => rows.push(vec![l]),
        }
    }
    for r in &mut rows {
        r.sort_by(|a, b| a.left.total_cmp(&b.left));
    }
    rows
}

/// What a table cell names, as words: the cell, and each thing it lists
/// ("Good hats/socks" → "good hat", "good sock"; "Red or blue widget"
/// → "red", "blue widget").
fn cell_names(cell: &str) -> Vec<Vec<String>> {
    let mut out = vec![words(cell), words(&strip_brackets(cell))];
    let t = strip_brackets(cell);
    for alt in t.split(" or ") {
        out.push(words(alt));
        // "Good hats/socks/caps": the words before the list go with each.
        if let Some((head, list)) = alt.rsplit_once(' ').filter(|(_, l)| l.contains('/')) {
            for item in list.split('/') {
                out.push(words(&format!("{head} {item}")));
            }
        } else if alt.contains('/') {
            out.extend(alt.split('/').map(words));
        }
    }
    // What is in brackets goes with each ("Hats/caps (cheap)" → "hat
    // cheap", "cap cheap").
    let tail = words(&cell.chars().skip_while(|&c| c != '(').collect::<String>());
    if !tail.is_empty() {
        let more: Vec<Vec<String>> = out.iter().filter(|w| !w.ends_with(&tail)).map(|w| [w.clone(), tail.clone()].concat()).collect();
        out.extend(more);
    }
    out.retain(|w| !w.is_empty());
    out
}

/// The opening paragraph of the section a table titled `title` is in:
/// the body text after the nearest heading before the table.
fn section_intro(pages: &[&Page], page: u32, title: Option<&str>, body: &(String, f32)) -> Option<String> {
    let mut all: Vec<Row> = Vec::new();
    for p in pages.iter().filter(|p| p.number + 2 >= page && p.number <= page) {
        all.extend(rows(p, body));
    }
    let heads = heading_family(&all, body);
    let tw = title.map(words).unwrap_or_default();
    let at = all.iter().position(|r| r.page == page && !tw.is_empty() && words(&r.text()) == tw).unwrap_or(all.len());
    let h = all[..at].iter().rposition(|r| is_heading(r, body) && caps(&r.text()) && heads.as_deref().is_none_or(|f| f == r.font.base()))?;
    // Only a section's heading (not an item's: the tables at the end of
    // a chapter of items are not the last item's).
    if all[h].font.size < body.1 * SECTION {
        return None;
    }
    // A short opening before the tables, not a section of descriptions.
    let between: usize = all[h + 1..at].iter().filter(|r| r.body).map(|r| r.text().len()).sum();
    if between > 2500 || all[h + 1..at].iter().any(|r| is_heading(r, body)) {
        return None;
    }
    let mut text = all[h].text().trim().to_owned();
    let mut n = 0;
    for r in &all[h + 1..at] {
        if is_heading(r, body) {
            break;
        }
        if !r.body {
            continue;
        }
        let line = r.text().split_whitespace().collect::<Vec<_>>().join(" ");
        let line = line.as_str();
        if n == 0 {
            text.push_str("\n\n");
        } else if let Some(stem) = text.strip_suffix('-').filter(|_| line.starts_with(char::is_lowercase)) {
            // A word broken at the line end: [`finish`] decides on the hyphen.
            text.truncate(stem.len());
            text.push(BREAK);
        } else {
            text.push(' ');
        }
        text.push_str(line);
        n += line.len();
        if n > 700 && sentence_end(line) {
            break;
        }
    }
    (n > 0).then_some(text)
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
    out.push_str(&format!("heading font: {:?}\n", heading_family(&all, &body)));
    for (i, r) in all.iter().enumerate() {
        let kind = if r.font.white() { "white" } else if is_run_in(r) { "RUNIN" } else if is_heading(r, &body) { "HEAD" } else if r.body { "body" } else { "other" };
        let sc = if is_run_in(r) { score(&r.lead_bold(), &variants, true) } else if !r.body { score(&r.text(), &variants, false) } else { None };
        out.push_str(&format!("{i:4} p{} c{:<2} {:5.0} {:5.0}/{:<4.0} {:<5} {:<24} {:?} {}\n", r.page, r.col, r.top, r.left, r.col_left, kind, format!("{} {}", r.font.base(), r.font.size), sc, r.text()));
    }
    for p in pages {
        out.push_str(&format!("anchor on {}: {:?} (as a rule: {:?})\n", p.number, anchor(&all, p.number, &variants, &body, false), anchor(&all, p.number, &variants, &body, true)));
    }
    out
}

/// The text of the anchor at row `i`: its heading's rows, or a run-in's
/// bold start.
fn anchor_text(rows: &[Row], i: usize, a: Anchor) -> String {
    match a {
        Anchor::RunIn => rows[i].lead_bold(),
        Anchor::Heading { lines } => heading_rows(rows, i, lines).map(|r| r.text().trim().to_owned()).collect::<Vec<_>>().join(" "),
    }
}

/// The rows of the heading at row `i`, `lines` long: those in its style.
fn heading_rows(rows: &[Row], i: usize, lines: usize) -> impl Iterator<Item = &Row> {
    let style = rows[i].style();
    rows[i..i + lines].iter().filter(move |r| r.style() == style)
}

/// Whether the anchor at row `i` is the very name (all its words).
fn names_exactly(rows: &[Row], i: usize, a: Anchor, variants: &[Vec<String>]) -> bool {
    score(&anchor_text(rows, i, a), variants, matches!(a, Anchor::RunIn)).is_some_and(|s| s.0 == 3)
}

/// The row the entry starts at, on page `p`. `Err` when ambiguous.
fn anchor(rows: &[Row], p: u32, variants: &[Vec<String>], body: &(String, f32), rule: bool) -> Option<Result<(usize, Anchor), ()>> {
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
        // A rule's heading may have a box's rows beside it, between its
        // own in reading order.
        let mut prev_top = r.top;
        let mut own = 0;
        for (n, h) in rows[i..].iter().take(if rule { 8 } else { 3 }).enumerate() {
            let beside = rule && n > 0 && h.style() != r.style() && h.page == r.page && !at_column_edge(h) && h.top - prev_top < r.height * 1.8;
            if beside {
                continue;
            }
            if n > 0 && (h.style() != r.style() || h.page != r.page || h.top - r.top > r.height * 3.5) || own >= 3 {
                break;
            }
            prev_top = h.top;
            own += 1;
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(h.text().trim());
            // A rule is not a heading that is its name and more ("WIDGET
            // TYPES" for "Widgets"): a section of its own.
            // (Short names only: "LIFT UP/SET DOWN WIDGET" is "Lift Up / Set Down".)
            let longer = |sc: &(u8, usize)| rule && sc.0 == 2 && variants.iter().all(|v| sc.1 > v.len() && v.len() <= 2);
            if let Some(sc) = score(&text, variants, false).filter(|sc| !longer(sc)).or_else(|| rule.then(|| score_list(&text, variants)).flatten()) {
                if best.is_none_or(|(b, _)| sc > b) {
                    best = Some((sc, n + 1));
                }
            }
        }
        // A rule: the whole heading must name it too, not only its first
        // rows ("WIDGET" of "WIDGET MAGIC THREATS" for "Widget Matrix
        // Threats").
        if rule {
            if let Some((_, lines)) = best {
                let mut whole = String::new();
                let (mut n, mut prev_top, mut own) = (0, r.top, 0);
                for (k, h) in rows[i..].iter().take(8).enumerate() {
                    if k > 0 && h.style() != r.style() && h.page == r.page && !at_column_edge(h) && h.top - prev_top < r.height * 1.8 {
                        continue;
                    }
                    if k > 0 && (h.style() != r.style() || h.page != r.page || h.col != r.col || h.top - prev_top > h.height * 1.8) || own >= 4 {
                        break;
                    }
                    whole.push(' ');
                    whole.push_str(h.text().trim());
                    (n, prev_top, own) = (k + 1, h.top, own + 1);
                }
                let short = |sc: &(u8, usize)| !(sc.0 == 2 && variants.iter().all(|v| sc.1 > v.len() && v.len() <= 2));
                // ("NAME: A SUBTITLE" names it by what comes before the colon.)
                let titled = whole.split_once(':').is_some_and(|(head, _)| score(head, variants, false).is_some_and(|sc| sc.0 == 3));
                if n > lines && !titled && score(&whole, variants, false).filter(short).or_else(|| score_list(&whole, variants)).is_none() {
                    best = None;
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
            // (A rule: not a narrow box's text interleaved beside it.)
            let boxed = |q: &Row| rule && q.page == r.page && q.col == r.col && (q.col_left - r.col_left).abs() > 20.0 && rows.iter().any(|o| o.page == q.page && o.col == q.col && (o.col_left - r.col_left).abs() < 2.0 && o.body && (o.top - q.top).abs() < q.height);
            let first_body = after.iter().take(6).find(|q| q.body && !boxed(q));
            let starts = first_body.is_some_and(|q| !q.text().trim_start().starts_with(char::is_lowercase));
            if near && starts {
                found.push((sc, false, i, Anchor::Heading { lines }));
            }
        }
    }
    let top = found.iter().map(|f| (f.0, f.1)).max()?;
    let mut best: Vec<_> = found.iter().filter(|f| (f.0, f.1) == top).collect();
    // A rule named by a section and by a smaller heading inside it is the
    // section's.
    if rule && best.len() > 1 {
        let size = |f: &&((u8, usize), bool, usize, Anchor)| rows[f.2].font.size;
        let big = best.iter().map(size).fold(0.0, f32::max);
        best.retain(|f| size(f) > big - 0.6);
    }
    match best.as_slice() {
        [one] => Some(Ok((one.2, one.3))),
        _ => Some(Err(())),
    }
}

/// Whether the page of anchor `i` names the record with its kind's word
/// elsewhere (any font, boxes too) while the anchor does not.
fn other_kind(rows: &[Row], i: usize, a: Anchor, variants: &[Vec<String>], kind: &[&str]) -> bool {
    let has_kind = |t: &str| words(t).iter().any(|w| kind.contains(&w.as_str()));
    let lines = match a {
        Anchor::Heading { lines } => lines,
        Anchor::RunIn => 1,
    };
    let own: String = heading_rows(rows, i, lines).map(Row::text).collect::<Vec<_>>().join(" ");
    if has_kind(&own) {
        return false;
    }
    let page = rows[i].page;
    // Titles only (not running text that names it).
    rows.iter().filter(|r| r.page == page && !r.body).any(|r| {
        let t = r.text();
        let w = words(&t);
        has_kind(&t) && variants.iter().any(|v| w.starts_with(v) && w.len() <= v.len() + 3)
    })
}

/// The font family most headings are set in.
fn heading_family(rows: &[Row], body: &(String, f32)) -> Option<String> {
    let mut n: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    // Headings with text right after them (table headers have rows of
    // cells after them, captions a picture).
    for (i, r) in rows.iter().enumerate().filter(|(_, r)| is_heading(r, body) && caps(&r.text())) {
        if rows[i + 1..].iter().take(3).any(|q| q.body && q.page == r.page) {
            *n.entry(r.font.base()).or_default() += 1;
        }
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
fn collect(rows: &[Row], start: usize, anchor: Anchor, body: &(String, f32), heads: Option<&str>, list: Option<f32>) -> Option<(String, Vec<(String, String)>)> {
    let rule = list.is_some();
    let first = &rows[start];
    let last_page = first.page + if rule { RULE_PAGES_AFTER } else { PAGES_AFTER };
    // A section's list of parts may run further than text.
    let last_listed = first.page + RULE_LIST_PAGES;
    // Rules: the size of the sub-sections' headings once the first is
    // passed; from then on only their titles are taken, as a list.
    let mut listing: Option<f32> = None;
    // The entry ended at a heading or a chapter (not at the last page).
    let mut ended = false;
    // (The end at a jump: the text after it is another entry's.)
    let mut done = false;
    let mut out: Vec<(String, Brk)> = Vec::new();
    let mut prev: Option<&Row> = None;
    let mut prose = false;
    let mut has_body = false;
    let mut jumps: Vec<(String, String)> = Vec::new();
    // The rows up to the last body text (headings after it, with nothing
    // of theirs, are left out).
    let mut through = 0;
    // A big title (a box, a new section) passed since the last text.
    let mut titled = false;
    let mut skip = match anchor {
        Anchor::Heading { lines } => lines,
        Anchor::RunIn => 0,
    };
    // The heading goes on in the rows right under it, in its style.
    if skip > 0 {
        while let (Some(last), Some(next)) = (rows.get(start + skip - 1), rows.get(start + skip)) {
            if next.style() == first.style() && next.page == last.page && next.col == last.col && next.top > last.top && next.top - last.top < last.height * 1.8 && skip < 4 {
                skip += 1;
            } else {
                break;
            }
        }
    }
    // The heading's own rows.
    if let Anchor::Heading { .. } = anchor {
        let title: Vec<String> = heading_rows(rows, start, skip).map(|r| r.text().trim().to_owned()).collect();
        out.push((title.join(" "), Brk::Para));
    }
    let item = first.font.size < body.1 * SECTION;
    for (i, r) in rows.iter().enumerate().skip(start + skip) {
        if r.page > last_page && (listing.is_none() || r.page > last_listed) {
            break;
        }
        // A rule's sub-section: a heading of a section's size, below the
        // entry's own level.
        let sub = rule && matches!(anchor, Anchor::Heading { .. }) && is_heading(r, body) && caps(&r.text()) && list.is_some_and(|l| r.font.size >= l) && r.font.size < first.font.size - 0.6 && (heads.is_none_or(|h| h == r.font.base()) || r.font.base() == first.font.base());
        // A smaller heading in the entry's heading font: a part of it
        // ("ADVANTAGES", a keyword line, a cost line).
        let part = matches!(anchor, Anchor::Heading { .. }) && !r.body && !r.font.white() && r.font.base() == first.font.base() && r.font.size < first.font.size - 0.6 && at_column_edge(r) && caps(&r.text());
        // A chapter's title (huge, often light on a dark banner) ends
        // every entry.
        if i > start && r.font.size >= body.1 * 2.0 && caps(&r.text()) {
            ended = true;
            break;
        }
        // Body text across the columns of a page that has columns is not
        // the entry's (credits, a dedication).
        if i > start && r.body && r.wide && !first.wide {
            // (A rule's sentence goes on past a page-wide table.)
            let open = rule && prev.is_some_and(|p| p.body && !sentence_end(p.text().trim_end()) && !p.text().trim_end().ends_with(':'));
            if open {
                continue;
            }
            ended = true;
            break;
        }
        if i > start {
            match anchor {
                Anchor::RunIn => {
                    // Headings in the book's heading font (a box's title in
                    // another font does not end the entry).
                    // (A block of three or more short "Label: value" lines
                    // right after it is its stat lines, not new entries.)
                    let stats = is_run_in(r) && prose && stat_block(rows, i);
                    if (is_run_in(r) && !stats) || (is_heading(r, body) && heads.is_none_or(|h| h == r.font.base())) {
                        ended = true;
                        break;
                    }
                }
                Anchor::Heading { .. } => {
                    let same = r.style() == first.style() && at_column_edge(r);
                    let higher = is_heading(r, body) && r.font.size > first.font.size + 0.6 && (r.font.base() == first.font.base() || heads.is_none_or(|h| h == r.font.base()));
                    if same && !prose {
                        // Entries that share one description: the next
                        // heading before any text joins this entry.
                        out.push((r.text().trim().to_owned(), Brk::Para));
                        prev = Some(r);
                        continue;
                    }
                    // After a box's title, an item's entry does not go on
                    // into the box's parts.
                    // (A chapter's big section titles are one level, whatever
                    // their size.)
                    let big = rule && is_heading(r, body) && r.font.size >= body.1 * 1.75 && first.font.size >= body.1 * 1.75;
                    if same || higher || big || (part && prose && item && titled) {
                        ended = true;
                        break;
                    }
                }
            }
        }
        if sub && listing.is_none_or(|size| (r.font.size - size).abs() <= 0.6) {
            // A title of two rows is one item.
            let goes_on = listing.is_some() && prev.is_some_and(|p| p.style() == r.style() && p.page == r.page && p.col == r.col && r.top > p.top && r.top - p.top < p.height * 1.8);
            match out.last_mut() {
                Some((t, _)) if goes_on && t.starts_with('•') => {
                    t.push(' ');
                    t.push_str(r.text().trim());
                }
                _ => out.push((format!("• {}", r.text().trim()), if listing.is_some() { Brk::Line } else { Brk::Para })),
            }
            listing = Some(r.font.size);
            // (A list is the entry's text: the next heading of its own
            // level ends it.)
            prose = true;
            has_body = true;
            through = out.len();
            prev = Some(r);
            continue;
        }
        if listing.is_some() {
            // The sub-sections' own text and parts are theirs.
            continue;
        }
        if !r.body {
            if part && (rule || r.page <= first.page + 1) {
                // A rule's part title of two rows is one line.
                let goes_on = rule && prev.is_some_and(|p| !p.body && p.style() == r.style() && p.page == r.page && p.col == r.col && r.top > p.top && r.top - p.top < p.height * 1.8);
                match out.last_mut() {
                    Some((t, _)) if goes_on => {
                        t.push(' ');
                        t.push_str(r.text().trim());
                    }
                    _ => out.push((r.text().trim().to_owned(), Brk::Para)),
                }
                prev = Some(r);
            } else if r.font.size >= body.1 * TITLE && caps(&r.text()) && !r.font.white() {
                titled = true;
            }
            continue;
        }
        // A rule: a narrow box's lines interleaved with the entry's in the
        // same column (their own left edge, side by side with the entry's
        // lines) are not the entry's.
        let near = prev.unwrap_or(first);
        let beside = |q: &Row| q.page == r.page && q.col == r.col && (q.col_left - near.col_left).abs() < 2.0 && (q.top - r.top).abs() < r.height;
        if rule && near.page == r.page && near.col == r.col && (near.col_left - r.col_left).abs() > 20.0 && rows.iter().any(beside) {
            continue;
        }
        let text = r.text();
        // At a jump to another column or page: after a finished sentence,
        // a fragment that starts in lower case (or with a digit) is the
        // rest of something else.
        if let Some(p) = prev.filter(|p| p.body && (p.col != r.col || p.page != r.page)) {
            let last = p.text();
            let last = last.trim_end();
            // ("see p." goes on with the page number.)
            let ended = sentence_end(last);
            let fragment = text.trim_start().starts_with(|c: char| c.is_lowercase() || c.is_ascii_digit() || c == ')');
            if ended && fragment {
                done = true;
                break;
            }
            let tail: String = last.chars().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect();
            jumps.push((tail, text.trim().chars().take(40).collect()));
        }
        let brk = match prev {
            _ if is_bullet(&text.chars().take(1).collect::<String>()) => Brk::Line,
            // A stat block's lines, one under the other.
            Some(p) if stat_line(p) && stat_line(r) && stat_block(rows, i) => Brk::Line,
            None => Brk::Para,
            Some(p) if !p.body || new_paragraph(p, r) => Brk::Para,
            Some(_) => Brk::Cont,
        };
        if !(r.lead_bold().trim().ends_with(':') && text.trim().chars().count() < 50) {
            prose = true;
        }
        titled = false;
        has_body = true;
        out.push((text.trim_end().to_owned(), brk));
        through = out.len();
        prev = Some(r);
    }
    // A rule's entry that would go on past its last page is not cut off.
    let ended = ended || done;
    if rule && !ended && rows.last().is_some_and(|r| r.page >= if listing.is_some() { last_listed } else { last_page }) {
        return None;
    }
    // Body text, not just headings.
    out.truncate(through);
    has_body.then(|| (join(&out), jumps))
}

/// A short "Label: value" line (see [`stat_block`]).
fn stat_line(r: &Row) -> bool {
    is_run_in(r) && r.text().chars().count() <= 40 && r.lead_bold().split_whitespace().count() <= 3
}

/// Whether row `i` starts (or is in) a block of three or more short
/// "Label: value" lines in a row: a stat block ("Vector: Injection",
/// "Speed: 1 Combat Turn" …).
fn stat_block(rows: &[Row], i: usize) -> bool {
    let short = stat_line;
    if !short(&rows[i]) {
        return false;
    }
    let before = rows[..i].iter().rev().take_while(|r| short(r)).count();
    let after = rows[i..].iter().take_while(|r| short(r)).count();
    before + after >= 3
}

/// Whether `t` ends a sentence: a full stop (not "see p."), or one
/// inside a closing quote ("… an “N”" goes on).
fn sentence_end(t: &str) -> bool {
    let t = t.trim_end();
    let inner = t.strip_suffix(['”', '"', ')']).unwrap_or(t);
    inner.ends_with(['.', '!', '?']) && !inner.ends_with("p.") && !inner.ends_with("pp.")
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
                    // "and/" + "or", "this—" + "that": no space.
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
            // "pre- or post-processing": a hyphen left hanging.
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
/// to the second letter: "ield" for "field", "lag" for "flag"): many of its words are
/// unknown elsewhere but known with an `f` put back. `own` is the book's
/// words, `others` those of other books.
pub fn lost_ligatures(own: &Vocab, others: &Vocab) -> bool {
    let (mut broken, mut fine) = (0u32, 0u32);
    for (w, n) in &own.0 {
        if w.contains("fi") || w.contains("fl") {
            fine += n;
        } else if mend(w, others).is_some() {
            broken += n;
        }
    }
    broken >= 5 && broken > fine
}

/// The word `w` with an `f` put back before an `i` or `l`, when other
/// books know it so, and far more often than without (some may have
/// lost a few ligatures too).
fn mend(w: &str, others: &Vocab) -> Option<String> {
    let chars: Vec<char> = w.chars().collect();
    let without = others.count(w);
    let mut best: Option<(u32, String)> = None;
    for (i, c) in chars.iter().enumerate() {
        if *c != 'i' && *c != 'l' || (i > 0 && chars[i - 1] == 'f') {
            continue;
        }
        let cand: String = chars[..i].iter().chain(std::iter::once(&'f')).chain(chars[i..].iter()).collect();
        let n = others.count(&cand);
        if n >= 2 && n > without.saturating_mul(10) && best.as_ref().is_none_or(|(m, _)| n > *m) {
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
        let fixed = (word.chars().count() >= 2 && own.count(&lower) > 0).then(|| mend(&lower, others)).flatten();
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
                s.push_str("<fontspec id=\"0\" size=\"13\" family=\"AB+BodySerif\" color=\"#000000\"/>\n<fontspec id=\"1\" size=\"18\" family=\"AB+Display\" color=\"#7e0f12\"/>\n<fontspec id=\"2\" size=\"15\" family=\"AB+Display\" color=\"#000000\"/>\n<fontspec id=\"3\" size=\"12\" family=\"AB+Display\" color=\"#000000\"/>\n<fontspec id=\"4\" size=\"12\" family=\"AB+Narrow\" color=\"#ffffff\"/>\n<fontspec id=\"5\" size=\"14\" family=\"AB+Narrow\" color=\"#000000\"/>\n<fontspec id=\"6\" size=\"20\" family=\"AB+Narrow\" color=\"#000000\"/>\n");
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

    /// A box with a title in another font inside an entry does not end
    /// it; a heading with nothing but a stat table after it is no entry.
    #[test]
    fn boxes_and_stat_titles() {
        let mut p = String::new();
        p += &t(100, 100, 200, 2, "SECTION ONE");
        p += &t(130, 100, 150, 2, "BEAM LAMP");
        p += &t(160, 100, 330, 0, "A lamp that throws a narrow beam of");
        p += &t(176, 100, 330, 0, "light across a room.");
        p += &t(210, 104, 200, 6, "BEAM RULES");
        p += &t(240, 104, 300, 4, "Boxed text on a dark ground.");
        p += &t(280, 100, 330, 0, "It runs for an hour.");
        p += &t(320, 100, 150, 3, "STAT LAMP");
        p += &t(338, 110, 300, 4, "4 2 1 500");
        p += &t(360, 100, 150, 2, "PLAIN LAMP");
        p += &t(380, 100, 330, 0, "A lamp.");
        p += &filler(420, 100, 30);
        p += &filler(100, 460, 30);
        let pages = parse_xml(&xml(&[&p]));
        assert_eq!(found(extract(&pages, 10, "Beam Lamp")), "BEAM LAMP\n\nA lamp that throws a narrow beam of light across a room.\n\nIt runs for an hour.");
        assert_eq!(extract(&pages, 10, "Stat Lamp"), Outcome::NotFound);
        // The next column goes on with the rest of another entry.
        let mut p = String::new();
        p += &t(900, 100, 150, 2, "CAT LAMP");
        p += &t(930, 100, 330, 0, "A lamp shaped like a cat.");
        p += &t(100, 460, 330, 0, "and the rest of a sentence from elsewhere.");
        p += &filler(300, 100, 30);
        p += &filler(300, 460, 30);
        let pages = parse_xml(&xml(&[&p]));
        assert_eq!(found(extract(&pages, 10, "Cat Lamp")), "CAT LAMP\n\nA lamp shaped like a cat.");
        // A mentor of the same name as a section, in a box of its own.
        let mut p = String::new();
        p += &t(100, 100, 150, 2, "OWLBEAR");
        p += &t(130, 100, 330, 0, "Owlbears are invented beasts.");
        p += &t(200, 460, 250, 4, "OWLBEAR MENTOR SPIRIT");
        p += &t(220, 460, 250, 4, "The invented mentor text.");
        p += &filler(300, 100, 30);
        p += &filler(300, 460, 30);
        let pages = parse_xml(&xml(&[&p]));
        let body = body_font(&pages).unwrap();
        assert_eq!(extract_kind(&pages, 10, "Owlbear", kind_words("mentors.xml"), &body), Outcome::Ambiguous);
        assert!(matches!(extract_kind(&pages, 10, "Owlbear", kind_words("critters.xml"), &body), Outcome::Found(_)));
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
        // Another book with the broken word once does not stop it.
        let mut v2 = v.clone();
        v2.add_page(&page(&["lonk", "flonk flonk flonk flonk flonk flonk flonk flonk flonk flonk flonk"]));
        assert_eq!(mend_ligatures("a lonk", &own, &v2), "a flonk");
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

    /// A rule chapter: a section (24), its sub-sections (18) and a part
    /// (15), invented text.
    fn rules_page() -> String {
        let mut p = String::from("<fontspec id=\"7\" size=\"24\" family=\"AB+Display\" color=\"#000000\"/>\n");
        p += &t(100, 100, 250, 7, "TUSSLING");
        p += &t(140, 100, 330, 0, "Tussling is an invented way of fighting.");
        p += &t(170, 100, 200, 1, "DUCKING");
        p += &t(200, 100, 330, 0, "Ducking makes you smaller.");
        p += &t(230, 100, 200, 2, "DUCKING LOW");
        p += &t(260, 100, 330, 0, "Lower still.");
        p += &t(290, 100, 200, 1, "BOUNCING");
        p += &t(320, 100, 330, 0, "Bouncing makes you higher.");
        p += &t(350, 100, 200, 2, "HOP, SKIP OR LEAP");
        p += &t(380, 100, 330, 0, "Three ways to leave the ground.");
        p += &t(420, 100, 250, 7, "RESTING");
        p += &t(460, 100, 330, 0, "Resting is the end of tussling.");
        p += &t(500, 100, 250, 7, "APPENDIX");
        p += &filler(540, 100, 28);
        p += &filler(100, 460, 40);
        p
    }

    #[test]
    fn rules_from_headings() {
        let pages = parse_xml(&xml(&[&rules_page()]));
        let body = body_font(&pages).unwrap();
        let rule = |name: &str| found(extract_rule(&pages, 10, name, &body, &[]));
        assert_eq!(rule("Tussling"), "TUSSLING\n\nTussling is an invented way of fighting.\n\n• DUCKING\n• BOUNCING", "a section: its text, then its sub-sections");
        assert_eq!(rule("Ducking"), "DUCKING\n\nDucking makes you smaller.\n\nDUCKING LOW\n\nLower still.", "a sub-section holds its parts");
        assert_eq!(rule("Skip"), "HOP, SKIP OR LEAP\n\nThree ways to leave the ground.", "a heading that names several");
        assert_eq!(rule("Leap"), "HOP, SKIP OR LEAP\n\nThree ways to leave the ground.");
        assert_eq!(extract_rule(&pages, 10, "Rolling", &body, &[]), Outcome::NotFound);
        // The rule list's page two off, and a page hinted.
        assert_eq!(found(extract_rule(&pages, 12, "Resting", &body, &[])), "RESTING\n\nResting is the end of tussling.");
        assert_eq!(found(extract_rule(&pages, 30, "Resting", &body, &[10])), "RESTING\n\nResting is the end of tussling.");
        // Items do not look that far.
        assert_eq!(extract(&pages, 12, "Resting"), Outcome::NotFound);
    }

    #[test]
    fn headings_that_list_actions() {
        let v = name_variants("Throw Sponge-Cake");
        assert_eq!(score_list("THROW CREAM-PIE, SPONGE-CAKE, FRUIT TART OR FLAN", &v), Some((2, 3)));
        assert_eq!(score_list("LIFT UP/SET DOWN WIDGET", &name_variants("Lift Up")), Some((2, 2)));
        assert_eq!(score_list("THROW CREAM-PIE, FRUIT TART", &v), None);
        assert_eq!(score_list("SPONGE-CAKE", &v), None, "not a list");
        assert_eq!(score_list("EJECT WIDGET CLIP", &name_variants("Eject Clip (Widget)")), Some((3, 3)), "the same words in another order");
        assert!(sentence_end("It ends here.") && sentence_end("“It ends.”") && !sentence_end("marked with an “N”") && !sentence_end("see p."));
    }

    #[test]
    fn outline() {
        let x = "<pdf2xml><page number=\"1\"></page><outline><item page=\"12\">Tussling</item><outline><item page=\"14\">Ducking &amp; Diving</item></outline><item page=\"40\">Ducking &amp; Diving</item></outline></pdf2xml>";
        let o = parse_outline(x);
        assert_eq!(o, vec![(12, "Tussling".to_owned()), (14, "Ducking & Diving".to_owned()), (40, "Ducking & Diving".to_owned())]);
        assert_eq!(outline_pages(&o, 10, "Tussling"), vec![12]);
        assert_eq!(outline_pages(&o, 30, "Tussling"), Vec::<u32>::new(), "too far");
        assert_eq!(outline_only(&o, "Tussling"), Some(12));
        assert_eq!(outline_only(&o, "Ducking & Diving"), None, "twice in the book");
    }

    #[test]
    fn a_heading_beside_a_box() {
        // A dark box's line at the same height as a heading in the next
        // column does not swallow the heading.
        let mut p = String::new();
        p += &t(100, 100, 300, 4, "Box text in light letters");
        p += &t(100, 420, 150, 2, "SIDE LAMP");
        p += &t(130, 420, 330, 0, "A lamp that sits beside things.");
        p += &t(160, 420, 150, 2, "OTHER LAMP");
        p += &filler(190, 420, 30);
        p += &filler(160, 60, 30);
        let pages = parse_xml(&xml(&[&p]));
        assert_eq!(found(extract(&pages, 10, "Side Lamp")), "SIDE LAMP\n\nA lamp that sits beside things.");
    }

    #[test]
    fn a_kind_is_not_its_section() {
        let mut p = String::new();
        p += &t(100, 100, 150, 2, "GIZMOS");
        p += &t(130, 100, 330, 0, "Gizmos come in colours.");
        p += &t(160, 100, 150, 3, "RED GIZMO");
        p += &t(180, 100, 330, 0, "Red ones are hot.");
        p += &t(210, 100, 150, 3, "GREEN GIZMO");
        p += &t(230, 100, 330, 0, "Green ones are cold.");
        p += &t(270, 100, 150, 2, "ACME");
        p += &t(300, 100, 330, 0, "Acme makes the Model X and the Model Y.");
        p += &t(340, 100, 150, 2, "WIDGETS");
        p += &t(370, 100, 330, 0, "Widgets.");
        p += &filler(400, 100, 30);
        p += &filler(100, 460, 40);
        let pages = parse_xml(&xml(&[&p]));
        assert_eq!(extract(&pages, 10, "Gizmo: Blue"), Outcome::NotFound, "a section of other entries");
        assert_eq!(found(extract(&pages, 10, "Acme: Model X")), "ACME\n\nAcme makes the Model X and the Model Y.", "a maker's section");
    }

    #[test]
    fn a_small_italic_word_inside_a_line() {
        // An italic term a size smaller sits a few points lower than its
        // line, between two parts of it.
        let mut p = String::new();
        p += &t(100, 100, 150, 2, "SOUL LAMP");
        p += "<text top=\"130\" left=\"100\" width=\"60\" height=\"15\" font=\"0\">It has a </text>\n";
        p += "<text top=\"133\" left=\"160\" width=\"50\" height=\"12\" font=\"5\"><i>wee soul</i></text>\n";
        p += "<text top=\"130\" left=\"210\" width=\"120\" height=\"15\" font=\"0\"> of its own.</text>\n";
        p += &t(160, 100, 150, 2, "OTHER LAMP");
        p += &filler(190, 100, 30);
        let pages = parse_xml(&xml(&[&p]));
        assert_eq!(found(extract(&pages, 10, "Soul Lamp")), "SOUL LAMP\n\nIt has a wee soul of its own.");
    }

    #[test]
    fn a_titled_box_and_looser_names() {
        // Two boxes over the page's columns: light text under a title,
        // set beside each other.
        let mut p = String::new();
        p += &t(100, 80, 140, 6, "GLOW WIDGET");
        p += &t(122, 60, 300, 4, "A widget that glows in the dark, and in the");
        p += &t(140, 60, 250, 4, "day too, only nobody can tell.");
        p += &t(170, 80, 140, 6, "SHY WIDGET");
        p += &t(192, 60, 300, 4, "This one is only here to say that the rest is");
        p += &filler(260, 60, 25);
        p += &filler(100, 460, 40);
        let pages = parse_xml(&xml(&[&p]));
        let body = body_font(&pages).unwrap();
        let get = |n: &str, goods| last_resort(&pages, 10, n, goods, &[], &body).map(|f| f.text.replace(BREAK, "-"));
        let glow = Some("GLOW WIDGET\n\nA widget that glows in the dark, and in the day too, only nobody can tell.".to_owned());
        assert_eq!(get("Glow Widget", false), glow);
        assert_eq!(get("Glow Widget Mk III", false), glow, "less its number");
        assert_eq!(get("Lamp Post: Glow Widget", false), glow, "less its kind");
        assert_eq!(get("Acme Glow Widget", true), glow, "less its maker");
        assert_eq!(get("Acme Glow Widget", false), None, "only goods have makers");
        assert_eq!(get("Shy Widget", false), None, "it goes on somewhere else");
        assert!(!loose_names("Ammo: Gauss").contains(&words("Ammo")), "a common word names nothing");
    }

    #[test]
    fn a_record_in_a_table() {
        let mut p = String::new();
        p += &t(100, 100, 200, 1, "BUYING WIDGETS");
        p += &t(130, 100, 330, 0, "Widgets of every kind are sold here.");
        p += &filler(150, 100, 20);
        p += &t(500, 100, 200, 6, "WIDGETS FOR SALE");
        p += &t(530, 110, 40, 5, "PRICE");
        p += &t(530, 180, 40, 5, "ITEM");
        p += &t(550, 110, 30, 4, "5¥");
        p += &t(550, 180, 150, 4, "Red or blue widget");
        p += &t(570, 110, 30, 4, "10¥");
        p += &t(570, 180, 150, 4, "Good hats/socks");
        p += &filler(100, 460, 40);
        let pages = parse_xml(&xml(&[&p]));
        let body = body_font(&pages).unwrap();
        let row = |n: &str| table_row(&pages, 10, n, &body);
        let blue = row("Blue Widget").unwrap();
        assert!(blue.starts_with("BUYING WIDGETS\n\nWidgets of every kind are sold here."), "the section's opening: {blue}");
        assert!(blue.ends_with("\n\nWIDGETS FOR SALE\n\nPRICE\tITEM\n5¥\tRed or blue widget"), "the title, header and row: {blue}");
        assert!(row("Good Socks").is_some_and(|t| t.ends_with("10¥\tGood hats/socks")), "one of a list");
        assert_eq!(row("Green Widget"), None);
        assert_eq!(cell_names("Good hats/socks"), vec![words("Good hats/socks"), words("Good hats/socks"), words("Good hats/socks"), words("good hats"), words("good socks")]);
        assert!(cell_names("Hats/caps (cheap)").contains(&words("caps cheap")), "the brackets go with each");
    }
}

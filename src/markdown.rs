//! Markdown in two flavours: syntax highlighting for the editor (the raw text is
//! kept intact so the cursor maps 1:1) and a rendered reader view.

use crate::theme::{self, icon, Palette};
use eframe::egui::{
    self,
    text::{ByteIndex, LayoutJob, LayoutSection},
    Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Layout, Margin, RichText, Sense, Stroke,
    TextFormat, Ui, Visuals,
};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag};
use scrap_core::links::{wikilinks_to_md, LinkStyle};
use std::path::Path;

pub use scrap_core::links::link_at;

const HEADING_SCALE: [f32; 6] = [1.75, 1.4, 1.2, 1.08, 1.0, 0.95];

fn colors(v: &Visuals) -> Palette {
    theme::palette_for(v.dark_mode)
}

fn prop(size: f32, color: Color32) -> TextFormat {
    TextFormat { font_id: FontId::proportional(size), color, ..Default::default() }
}

fn bold(size: f32, color: Color32) -> TextFormat {
    TextFormat { font_id: FontId::new(size, theme::semibold()), color, ..Default::default() }
}

fn mono(size: f32, color: Color32, background: Color32) -> TextFormat {
    TextFormat { font_id: FontId::monospace(size * 0.88), color, background, ..Default::default() }
}

// ---------------------------------------------------------------------------
// Editor highlighting
// ---------------------------------------------------------------------------

/// Row height of editor text at `size`; an image line's preview goes below this.
pub fn editor_row_height(size: f32) -> f32 {
    (size * 1.4).ceil()
}

/// `![alt](url)` alone on a line (surrounding spaces allowed): the url.
pub fn image_line(line: &str) -> Option<&str> {
    let t = line.trim();
    let rest = t.strip_prefix("![")?;
    let close = rest.find("](")?;
    let url = rest[close + 2..].strip_suffix(')')?;
    (!url.is_empty() && !url.contains(')')).then_some(url.trim())
}

/// A YouTube link alone on a line, bare, `<url>` or `[title](url)`: the url.
pub fn video_line(line: &str) -> Option<&str> {
    let t = line.trim();
    let url = match t.strip_prefix('[') {
        Some(rest) => rest.split_once("](")?.1.strip_suffix(')')?,
        None => t.trim_start_matches('<').trim_end_matches('>'),
    };
    crate::youtube::video_id(url).map(|_| url.trim())
}

/// A line the editor shows a preview under: an image, or a YouTube video.
pub fn preview_line(line: &str) -> Option<&str> {
    image_line(line).or_else(|| video_line(line))
}

/// Syntax-highlights markdown for the editor. `image_room` gives the height to leave free
/// below a line that is just an image (the editor paints the picture there), or 0.
pub fn highlight(text: &str, visuals: &Visuals, size: f32, image_room: &dyn Fn(&str) -> f32) -> LayoutJob {
    let c = colors(visuals);
    let base = prop(size, c.text);
    let mut job = LayoutJob::default();
    let mut in_fence = false;
    // The note's properties (front matter) stay in the background.
    let front_matter = text.len() - scrap_core::meta::body(text).len();
    let mut offset = 0;

    for line in text.split_inclusive('\n') {
        let at = offset;
        offset += line.len();
        if at < front_matter {
            job.append(line, 0.0, prop(size * 0.85, c.faint));
            continue;
        }
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();

        if !in_fence {
            if let Some(room) = preview_line(line).map(image_room).filter(|&h| h > 0.0) {
                // Text at the top of the row; the row's last character is made tall enough
                // to leave the picture's room below it.
                let body = line.trim_end_matches(['\n', '\r']);
                let cut = body.char_indices().last().map_or(0, |(i, _)| i);
                let (head, last) = body.split_at(cut);
                let top = TextFormat { valign: egui::Align::TOP, ..prop(size, c.faint) };
                job.append(head, 0.0, top.clone());
                let tall = TextFormat { line_height: Some(editor_row_height(size) + room), ..top };
                job.append(last, 0.0, tall);
                job.append(&line[body.len()..], 0.0, base.clone());
                continue;
            }
        }

        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            job.append(line, 0.0, mono(size, c.faint, Color32::TRANSPARENT));
            continue;
        }
        if in_fence {
            job.append(line, 0.0, mono(size, c.green, c.code_bg));
            continue;
        }

        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with([' ', '\t']) {
            let scaled = size * HEADING_SCALE[hashes - 1];
            let marker = indent + hashes;
            job.append(&line[..marker], 0.0, prop(scaled, c.faint));
            inline(&mut job, &line[marker..], &bold(scaled, c.yellow), &c);
            continue;
        }

        if is_rule(trimmed) {
            job.append(line, 0.0, prop(size, c.faint));
            continue;
        }

        let marker = indent + list_prefix(trimmed);
        let mut body = base.clone();
        if trimmed.starts_with('>') {
            body.color = c.gray;
            body.italics = true;
        }
        if marker > indent {
            job.append(&line[..marker], 0.0, prop(size, c.orange));
        } else if marker > 0 {
            job.append(&line[..marker], 0.0, base.clone());
        }
        inline(&mut job, &line[marker..], &body, &c);
    }
    job
}

fn is_rule(t: &str) -> bool {
    let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3 && ['-', '*', '_'].iter().any(|&m| compact.chars().all(|c| c == m))
}

fn list_prefix(t: &str) -> usize {
    if let Some(item) = scrap_core::lists::item(t) {
        return item.prefix;
    }
    if t.starts_with("> ") {
        return 2;
    }
    usize::from(t.starts_with('>'))
}

fn inline(job: &mut LayoutJob, s: &str, f: &TextFormat, c: &Palette) {
    let mut i = 0;
    let mut plain = 0;
    while i < s.len() {
        if let Some((open, color)) = s[i..].starts_with('<').then(|| scrap_core::colors::open_tag(&s[i..])).flatten() {
            if let Some(close) = s[i + open..].find(scrap_core::colors::CLOSE) {
                if plain < i {
                    job.append(&s[plain..i], 0.0, f.clone());
                }
                let weak = TextFormat { color: c.faint, ..f.clone() };
                let (a, z) = (i + open, i + open + close);
                job.append(&s[i..a], 0.0, weak.clone());
                let colored = TextFormat { color: c.text_color(color).unwrap_or(f.color), ..f.clone() };
                inline(job, &s[a..z], &colored, c);
                let end = z + scrap_core::colors::CLOSE.len();
                job.append(&s[z..end], 0.0, weak);
                i = end;
                plain = end;
                continue;
            }
        }
        if let Some((end, parts)) = token(s, i, f, c) {
            if plain < i {
                job.append(&s[plain..i], 0.0, f.clone());
            }
            for (a, z, fmt) in parts {
                if a < z {
                    job.append(&s[a..z], 0.0, fmt);
                }
            }
            i = end;
            plain = end;
            continue;
        }
        i += s[i..].chars().next().map_or(1, char::len_utf8);
    }
    if plain < s.len() {
        job.append(&s[plain..], 0.0, f.clone());
    }
}

type Parts = Vec<(usize, usize, TextFormat)>;

/// Recognises one inline token starting at byte `i`; returns its end and styled pieces.
fn token(s: &str, i: usize, f: &TextFormat, c: &Palette) -> Option<(usize, Parts)> {
    let rest = &s[i..];
    let weak = TextFormat { color: c.faint, ..f.clone() };
    let link = TextFormat { color: c.blue, ..f.clone() };

    if let Some(after) = rest.strip_prefix('`') {
        let close = after.find('`')? + 1;
        let code = TextFormat {
            font_id: FontId::monospace(f.font_id.size * 0.88),
            background: c.code_bg,
            ..f.clone()
        };
        return Some((i + close + 1, vec![(i, i + close + 1, code)]));
    }
    if rest.starts_with("[[") {
        let close = rest.find("]]")?;
        return Some((
            i + close + 2,
            vec![(i, i + 2, weak.clone()), (i + 2, i + close, link), (i + close, i + close + 2, weak)],
        ));
    }
    for marker in ["**", "__", "~~"] {
        if rest.starts_with(marker) {
            let close = rest[2..].find(marker)?;
            if close == 0 {
                return None;
            }
            let (a, z) = (i + 2, i + 2 + close);
            let mut inner = f.clone();
            if marker == "~~" {
                inner.strikethrough = Stroke::new(1.0_f32, c.muted);
                inner.color = c.muted;
            } else {
                inner.font_id = FontId::new(f.font_id.size, theme::semibold());
            }
            return Some((z + 2, vec![(i, a, weak.clone()), (a, z, inner), (z, z + 2, weak)]));
        }
    }
    if rest.starts_with('*') && rest[1..].starts_with(|ch: char| !ch.is_whitespace() && ch != '*') {
        let close = rest[1..].find('*')? + 1;
        let italic = TextFormat { italics: true, ..f.clone() };
        let z = i + close;
        return Some((z + 1, vec![(i, i + 1, weak.clone()), (i + 1, z, italic), (z, z + 1, weak)]));
    }
    // Links and images: [text](url), ![alt](url).
    let bang = rest.starts_with("![");
    if rest.starts_with('[') || bang {
        let open = usize::from(bang);
        let mid = rest.find("](")?;
        if rest[open + 1..mid].contains('[') {
            return None;
        }
        let end = mid + rest[mid..].find(')')?;
        return Some((
            i + end + 1,
            vec![
                (i, i + open + 1, weak.clone()),
                (i + open + 1, i + mid, link),
                (i + mid, i + end + 1, weak),
            ],
        ));
    }
    if rest.starts_with('#') && (i == 0 || s.as_bytes()[i - 1] == b' ') {
        let len = rest[1..]
            .find(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/')))
            .unwrap_or(rest.len() - 1);
        if len > 0 {
            return Some((i + 1 + len, vec![(i, i + 1 + len, TextFormat { color: c.aqua, ..f.clone() })]));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

/// Where relative image links in a note point.
pub struct Images<'a> {
    pub root: &'a Path,
    pub note_rel: &'a str,
}

/// Highlights case-insensitive find `matches` (byte ranges in `job.text`) inside a `LayoutJob`.
pub fn highlight_matches(job: &mut LayoutJob, matches: &[(usize, usize)], active: usize, visuals: &Visuals) {
    if matches.is_empty() {
        return;
    }
    let c = colors(visuals);
    let active_bg = c.orange.gamma_multiply(0.55);
    let other_bg = c.yellow.gamma_multiply(0.30);
    let old_sections = std::mem::take(&mut job.sections);
    let mut sections = Vec::with_capacity(old_sections.len() + matches.len() * 2);
    let mut m_idx = 0;

    for sec in old_sections {
        let s_start = sec.byte_range.start.0;
        let s_end = sec.byte_range.end.0;
        let mut cursor = s_start;
        let mut first = true;

        while m_idx < matches.len() && matches[m_idx].1 <= s_start {
            m_idx += 1;
        }
        let mut k = m_idx;
        while k < matches.len() && matches[k].0 < s_end {
            let (m_start, m_end) = matches[k];
            let o_start = m_start.max(s_start);
            let o_end = m_end.min(s_end);
            if o_start > cursor {
                sections.push(LayoutSection {
                    leading_space: if first { sec.leading_space } else { 0.0 },
                    byte_range: ByteIndex(cursor)..ByteIndex(o_start),
                    format: sec.format.clone(),
                });
                first = false;
            }
            if o_end > o_start {
                let mut fmt = sec.format.clone();
                fmt.background = if k == active { active_bg } else { other_bg };
                sections.push(LayoutSection {
                    leading_space: if first { sec.leading_space } else { 0.0 },
                    byte_range: ByteIndex(o_start)..ByteIndex(o_end),
                    format: fmt,
                });
                first = false;
            }
            cursor = o_end;
            if m_end <= s_end {
                k += 1;
            } else {
                break;
            }
        }
        if cursor < s_end {
            sections.push(LayoutSection {
                leading_space: if first { sec.leading_space } else { 0.0 },
                byte_range: ByteIndex(cursor)..ByteIndex(s_end),
                format: sec.format,
            });
        }
    }
    job.sections = sections;
}

/// A markdown heading found in a note, for the Outline panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub title: String,
    pub byte_offset: usize,
    pub index: usize,
}

/// Extracts ATX headings (`# `..`###### `) skipping YAML front matter and fenced code blocks.
pub fn headings(src: &str) -> Vec<Heading> {
    let mut out = Vec::new();
    let front_matter = src.len() - scrap_core::meta::body(src).len();
    let mut in_fence = false;
    let mut offset = 0;

    for line in src.split_inclusive('\n') {
        let at = offset;
        offset += line.len();
        if at < front_matter {
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with([' ', '\t']) {
            let mut title = trimmed[hashes..].trim();
            title = title.trim_end_matches('#').trim();
            if !title.is_empty() {
                let index = out.len();
                out.push(Heading { level: hashes as u8, title: title.to_string(), byte_offset: at, index });
            }
        }
    }
    out
}

/// Options controlling rendered preview behavior.
pub struct PreviewOptions<'a> {
    pub word_wrap: bool,
    pub render_mermaid: bool,
    pub find_query: &'a str,
    pub find_active: usize,
    pub find_jump: bool,
    pub jump_heading: Option<usize>,
}

/// Side effects and metadata produced by rendering the preview.
#[derive(Default)]
pub struct PreviewOutput {
    pub clicked: Option<String>,
    pub copied_code: bool,
    pub find_count: usize,
    pub zoom_mermaid: Option<(String, std::sync::Arc<[u8]>)>,
    pub zoom_image: Option<(String, String)>,
}

/// Renders markdown; returns clicked links, code-copy events, and find match count.
pub fn preview(ui: &mut Ui, src: &str, size: f32, images: &Images, preview_opts: PreviewOptions<'_>) -> PreviewOutput {
    let md = wikilinks_to_md(src, LinkStyle::AngleBrackets);
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    ui.spacing_mut().item_spacing.y = 4.0;
    let mut r = Renderer::new(size, colors(ui.visuals()), preview_opts);
    for event in Parser::new_ext(&md, opts) {
        r.event(ui, event, images);
    }
    r.flush(ui);
    PreviewOutput {
        clicked: r.clicked,
        copied_code: r.copied_code,
        find_count: r.find_count,
        zoom_mermaid: r.zoom_mermaid,
        zoom_image: r.zoom_image,
    }
}

#[derive(Clone, Default)]
struct SpanStyle {
    strong: bool,
    emph: bool,
    strike: bool,
    code: bool,
    link: Option<String>,
    color: Option<Color32>,
    /// A checklist box: its index among the note's checklist items, to tick it on click.
    task: Option<usize>,
}

struct Span {
    text: String,
    style: SpanStyle,
}

enum Open {
    Para,
    Heading(usize),
    Quote,
    List,
    Item,
    Code,
    Emph,
    Strong,
    Strike,
    Link,
    Image(String),
    Table,
    Row,
    Cell,
    Skip,
    Other,
}

#[derive(Default)]
struct Table {
    rows: Vec<Vec<Vec<Span>>>,
    row: Vec<Vec<Span>>,
}

struct Renderer {
    size: f32,
    c: Palette,
    spans: Vec<Span>,
    style: SpanStyle,
    stack: Vec<Open>,
    lists: Vec<Option<u64>>,
    quote: usize,
    bullet: Option<String>,
    heading: Option<usize>,
    heading_count: usize,
    jump_heading: Option<usize>,
    code: Option<(String, String)>,
    code_blocks: usize,
    table: Option<Table>,
    skip: usize,
    tables: usize,
    clicked: Option<String>,
    copied_code: bool,
    word_wrap: bool,
    render_mermaid: bool,
    zoom_mermaid: Option<(String, std::sync::Arc<[u8]>)>,
    zoom_image: Option<(String, String)>,
    find_query: String,
    find_active: usize,
    find_jump: bool,
    find_count: usize,
    /// For each open `<span>`: the text colour to restore when it closes.
    spans_open: Vec<Option<Color32>>,
    /// Checklist items seen so far.
    tasks: usize,
}

impl Renderer {
    fn new(size: f32, c: Palette, opts: PreviewOptions<'_>) -> Self {
        Renderer {
            size,
            c,
            spans: Vec::new(),
            style: SpanStyle::default(),
            stack: Vec::new(),
            lists: Vec::new(),
            quote: 0,
            bullet: None,
            heading: None,
            heading_count: 0,
            jump_heading: opts.jump_heading,
            code: None,
            code_blocks: 0,
            table: None,
            skip: 0,
            tables: 0,
            clicked: None,
            copied_code: false,
            word_wrap: opts.word_wrap,
            render_mermaid: opts.render_mermaid,
            zoom_mermaid: None,
            zoom_image: None,
            find_query: opts.find_query.to_string(),
            find_active: opts.find_active,
            find_jump: opts.find_jump,
            find_count: 0,
            spans_open: Vec::new(),
            tasks: 0,
        }
    }

    /// Applies a `<span>` or `</span>` tag; false if `html` is something else.
    fn span_html(&mut self, html: &str) -> bool {
        let html = html.trim();
        if html.eq_ignore_ascii_case(scrap_core::colors::CLOSE) {
            if let Some(previous) = self.spans_open.pop() {
                self.style.color = previous;
            }
            return true;
        }
        match scrap_core::colors::span_tag(html) {
            Some((len, color)) if len == html.len() => {
                self.spans_open.push(self.style.color);
                if let Some(color) = color.and_then(|v| self.c.text_color(v)) {
                    self.style.color = Some(color);
                }
                true
            }
            _ => false,
        }
    }

    fn push(&mut self, text: &str) {
        if self.skip > 0 {
            return;
        }
        self.spans.push(Span { text: text.to_string(), style: self.style.clone() });
    }

    fn event(&mut self, ui: &mut Ui, event: Event, images: &Images) {
        match event {
            Event::Start(tag) => self.start(ui, tag),
            Event::End(_) => self.end(ui, images),
            Event::Text(t) => match &mut self.code {
                Some((_, code)) => code.push_str(&t),
                None => self.push(&t),
            },
            Event::Code(t) => {
                if self.skip == 0 {
                    let style = SpanStyle { code: true, ..self.style.clone() };
                    self.spans.push(Span { text: t.to_string(), style });
                }
            }
            Event::InlineHtml(t) if self.code.is_none() && self.span_html(&t) => {}
            Event::Html(t) | Event::InlineHtml(t) => match &mut self.code {
                Some((_, code)) => code.push_str(&t),
                None => self.push(&t),
            },
            Event::SoftBreak => self.push(" "),
            Event::HardBreak => self.push("\n"),
            Event::Rule => {
                self.flush(ui);
                ui.add_space(self.size * 0.4);
                let r = ui.available_rect_before_wrap();
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, self.c.border));
                ui.add_space(self.size * 0.6);
            }
            Event::TaskListMarker(done) => {
                if self.skip == 0 {
                    // The checkbox replaces a bullet; a numbered checklist keeps its numbers.
                    if !self.bullet.as_deref().is_some_and(|b| b.starts_with(|c: char| c.is_ascii_digit())) {
                        self.bullet = Some(String::new());
                    }
                    let (glyph, color) = if done { (icon::CHECK_SQUARE, self.c.accent) } else { (icon::SQUARE, self.c.faint) };
                    let style = SpanStyle { color: Some(color), task: Some(self.tasks), ..SpanStyle::default() };
                    self.tasks += 1;
                    self.spans.push(Span { text: format!("{glyph}  "), style });
                    if done {
                        self.style.strike = true;
                        self.style.color = Some(self.c.muted);
                    }
                }
            }
            Event::FootnoteReference(t) => self.push(&format!("[^{t}]")),
            _ => {}
        }
    }

    fn start(&mut self, ui: &mut Ui, tag: Tag) {
        let open = match tag {
            Tag::Paragraph => Open::Para,
            Tag::Heading { level, .. } => {
                self.flush(ui);
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                self.heading = Some(level);
                ui.add_space(self.size * if level <= 2 { 0.9 } else { 0.6 });
                Open::Heading(level)
            }
            Tag::BlockQuote(..) => {
                self.flush(ui);
                self.quote += 1;
                Open::Quote
            }
            Tag::CodeBlock(kind) => {
                self.flush(ui);
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
                Open::Code
            }
            Tag::List(start) => {
                self.flush(ui);
                self.lists.push(start);
                Open::List
            }
            Tag::Item => {
                self.flush(ui);
                self.bullet = Some(match self.lists.last_mut() {
                    Some(Some(n)) => {
                        let b = format!("{n}.  ");
                        *n += 1;
                        b
                    }
                    _ => "•  ".to_string(),
                });
                Open::Item
            }
            Tag::Emphasis => {
                self.style.emph = true;
                Open::Emph
            }
            Tag::Strong => {
                self.style.strong = true;
                Open::Strong
            }
            Tag::Strikethrough => {
                self.style.strike = true;
                Open::Strike
            }
            Tag::Link { dest_url, .. } => {
                self.style.link = Some(dest_url.to_string());
                Open::Link
            }
            Tag::Image { dest_url, .. } => {
                // Images are drawn as blocks of their own; their alt text is skipped.
                self.flush(ui);
                self.skip += 1;
                Open::Image(dest_url.to_string())
            }
            Tag::Table(_) => {
                self.flush(ui);
                self.table = Some(Table::default());
                Open::Table
            }
            Tag::TableHead | Tag::TableRow => Open::Row,
            Tag::TableCell => {
                self.spans.clear();
                Open::Cell
            }
            Tag::MetadataBlock(_) => {
                self.skip += 1;
                Open::Skip
            }
            _ => Open::Other,
        };
        self.stack.push(open);
    }

    fn end(&mut self, ui: &mut Ui, images: &Images) {
        match self.stack.pop() {
            Some(Open::Para) => {
                if let Some((url, title)) = self.video_paragraph() {
                    self.spans.clear();
                    self.video(ui, &url, title.as_deref());
                    return;
                }
                self.flush(ui);
                ui.add_space(if self.lists.is_empty() { self.size * 0.7 } else { 2.0 });
            }
            Some(Open::Heading(level)) => {
                let should_scroll = self.jump_heading == Some(self.heading_count);
                let rect = self.flush(ui);
                if should_scroll {
                    if let Some(rect) = rect {
                        ui.scroll_to_rect(rect, Some(Align::TOP));
                    }
                }
                self.heading_count += 1;
                self.heading = None;
                if level <= 2 {
                    ui.add_space(4.0);
                    let r = ui.available_rect_before_wrap();
                    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, self.c.border));
                }
                ui.add_space(self.size * 0.45);
            }
            Some(Open::Quote) => {
                self.flush(ui);
                self.quote = self.quote.saturating_sub(1);
            }
            Some(Open::List) => {
                self.flush(ui);
                self.lists.pop();
                if self.lists.is_empty() {
                    ui.add_space(self.size * 0.6);
                }
            }
            Some(Open::Item) => {
                self.flush(ui);
                self.style.strike = false;
                self.style.color = None;
            }
            Some(Open::Code) => {
                let (lang, code) = self.code.take().unwrap_or_default();
                self.code_block(ui, &lang, &code);
            }
            Some(Open::Emph) => self.style.emph = false,
            Some(Open::Strong) => self.style.strong = false,
            Some(Open::Strike) => self.style.strike = false,
            Some(Open::Link) => self.style.link = None,
            Some(Open::Image(url)) => {
                self.skip = self.skip.saturating_sub(1);
                self.image(ui, &url, images);
            }
            Some(Open::Cell) => {
                let cell = std::mem::take(&mut self.spans);
                if let Some(t) = &mut self.table {
                    t.row.push(cell);
                }
            }
            Some(Open::Row) => {
                if let Some(t) = &mut self.table {
                    let row = std::mem::take(&mut t.row);
                    t.rows.push(row);
                }
            }
            Some(Open::Table) => {
                if let Some(t) = self.table.take() {
                    self.table_ui(ui, t);
                }
            }
            Some(Open::Skip) => self.skip = self.skip.saturating_sub(1),
            _ => {}
        }
    }

    /// The YouTube link a paragraph consists of, if that's all it is, and its title (the
    /// link text, when that isn't just the url).
    fn video_paragraph(&self) -> Option<(String, Option<String>)> {
        if self.table.is_some() || self.bullet.is_some() || self.spans.is_empty() {
            return None;
        }
        let first = self.spans[0].style.link.clone();
        let url = match first {
            Some(link) if self.spans.iter().all(|s| s.style.link.as_ref() == Some(&link)) => link,
            None if self.spans.iter().all(|s| s.style.link.is_none()) => {
                self.spans.iter().map(|s| s.text.as_str()).collect::<String>().trim().to_string()
            }
            _ => return None,
        };
        crate::youtube::video_id(&url)?;
        let text: String = self.spans.iter().map(|s| s.text.as_str()).collect();
        let text = text.trim();
        let title = (!text.is_empty() && text != url).then(|| text.to_string());
        Some((url, title))
    }

    fn video(&mut self, ui: &mut Ui, url: &str, title: Option<&str>) {
        let Some(id) = crate::youtube::video_id(url) else { return };
        ui.add_space(4.0);
        if crate::youtube::card(ui, url, id) {
            self.clicked = Some(url.to_string());
        }
        if let Some(title) = title {
            ui.add_space(2.0);
            ui.label(RichText::new(title).size(self.size * 0.9).color(self.c.muted));
        }
        ui.add_space(self.size * 0.7);
    }

    fn image(&mut self, ui: &mut Ui, url: &str, images: &Images) {
        if crate::youtube::video_id(url).is_some() {
            self.video(ui, url, None);
            return;
        }
        let local = scrap_core::attachments::resolve(images.note_rel, url).map(|rel| images.root.join(rel));
        match local {
            Some(path) if path.exists() => {
                ui.add_space(4.0);
                let uri = crate::attach::file_uri(&path);
                let width = ui.available_width();
                let resp = ui.add(
                    egui::Image::new(uri.clone())
                        .fit_to_original_size(1.0)
                        .max_width(width)
                        .corner_radius(CornerRadius::same(10))
                        .show_loading_spinner(true)
                        .sense(Sense::click()),
                );
                if resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Click to expand")
                    .clicked()
                {
                    let title = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Image".into());
                    self.zoom_image = Some((title, uri));
                }
                ui.add_space(self.size * 0.6);
            }
            _ => {
                // Web images and missing files: show a link instead.
                let label = format!("{}  {}", icon::IMAGE, url.rsplit('/').next().unwrap_or(url));
                let resp = ui.link(RichText::new(label).size(self.size * 0.9));
                if resp.on_hover_text(url).clicked() && url.contains("://") {
                    self.clicked = Some(url.to_string());
                }
            }
        }
    }

    /// Lays out the pending inline spans as one wrapped block.
    fn flush(&mut self, ui: &mut Ui) -> Option<egui::Rect> {
        if self.table.is_some() {
            return None;
        }
        let bullet = self.bullet.take();
        if self.spans.is_empty() && bullet.as_deref().is_none_or(str::is_empty) {
            return None;
        }
        let spans = std::mem::take(&mut self.spans);
        let list_indent = self.lists.len().saturating_sub(1) as f32 * 22.0;
        let indent = list_indent + self.quote as f32 * 16.0;
        let size = self.heading.map_or(self.size, |h| self.size * HEADING_SCALE[h - 1]);
        let heading = self.heading.is_some();
        let quote = self.quote;
        let c = self.c;
        let mut clicked = None;

        let resp = ui.horizontal(|ui| {
            ui.add_space(indent);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.spacing_mut().item_spacing.y = size * 0.3;
                if let Some(b) = bullet.as_deref().filter(|b| !b.is_empty()) {
                    ui.label(RichText::new(b).size(size).color(c.orange));
                }
                for span in &spans {
                    if let Some(url) = span_ui(
                        ui,
                        span,
                        size,
                        heading,
                        quote > 0,
                        &c,
                        &self.find_query,
                        self.find_active,
                        self.find_jump,
                        &mut self.find_count,
                    ) {
                        clicked = Some(url);
                    }
                }
            });
        });

        let rect = resp.response.rect;
        for q in 0..quote {
            let x = rect.left() + list_indent + q as f32 * 16.0 + 3.0;
            ui.painter().vline(x, rect.y_range(), Stroke::new(3.0, c.gray.gamma_multiply(0.6)));
        }
        if clicked.is_some() {
            self.clicked = clicked;
        }
        Some(rect)
    }

    fn code_block(&mut self, ui: &mut Ui, lang: &str, code: &str) {
        self.code_blocks += 1;
        let trimmed = code.trim_end_matches('\n');
        if self.render_mermaid && lang.eq_ignore_ascii_case("mermaid") {
            self.mermaid_block(ui, trimmed);
            return;
        }
        let c = self.c;
        let font = FontId::monospace(self.size * 0.86);
        let matches = crate::app::find_matches(trimmed, &self.find_query);
        let block_start = self.find_count;
        let active_in_block = if self.find_jump && self.find_active >= block_start && self.find_active < block_start + matches.len() {
            Some(self.find_active - block_start)
        } else {
            None
        };
        let mut job = crate::syntax::highlight_code(trimmed, lang, font, &c);
        if !matches.is_empty() {
            let local_active = if self.find_active >= block_start { self.find_active - block_start } else { usize::MAX };
            highlight_matches(&mut job, &matches, local_active, ui.visuals());
        }
        self.find_count += matches.len();

        let resp = egui::Frame::new()
            .fill(c.code_bg)
            .stroke(Stroke::new(1.0, c.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    if !lang.is_empty() {
                        ui.label(RichText::new(lang).family(FontFamily::Monospace).size(11.5).color(c.muted));
                    }
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        let copy_text = format!("{} Copy", icon::COPY);
                        let copy_font = FontId::proportional(11.5);
                        let g = ui.painter().layout_no_wrap(copy_text.clone(), copy_font.clone(), c.muted);
                        let btn_size = egui::vec2(g.size().x + 14.0, 22.0);
                        let (rect, resp) = ui.allocate_exact_size(btn_size, Sense::click());
                        if ui.is_rect_visible(rect) {
                            if resp.hovered() {
                                ui.painter().rect_filled(rect, CornerRadius::same(6), c.hover);
                            }
                            let fg = if resp.hovered() { c.text } else { c.muted };
                            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, copy_text, copy_font, fg);
                        }
                        if resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Copy code").clicked() {
                            ui.ctx().copy_text(trimmed.to_string());
                            self.copied_code = true;
                        }
                    });
                });
                ui.add_space(4.0);
                if self.word_wrap {
                    job.wrap.max_width = ui.available_width().max(1.0);
                    ui.add(egui::Label::new(job).wrap());
                } else {
                    job.wrap.max_width = f32::INFINITY;
                    egui::ScrollArea::horizontal().id_salt(("code_block", self.code_blocks)).show(ui, |ui| {
                        ui.add(egui::Label::new(job).extend());
                    });
                }
            });
        if active_in_block.is_some() {
            resp.response.scroll_to_me(Some(Align::Center));
        }
        ui.add_space(self.size * 0.7);
    }

    fn mermaid_block(&mut self, ui: &mut Ui, source: &str) {
        let c = self.c;
        let id = egui::Id::new(("mermaid_show_code", self.code_blocks));
        let mut show_code: bool = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
        let state = if show_code {
            None
        } else {
            Some(crate::mermaid::render_cached(ui.ctx(), source, &c, ui.visuals().dark_mode))
        };
        let ready = match &state {
            Some(crate::mermaid::DiagramState::Ready { uri, bytes }) => Some((uri.clone(), bytes.clone())),
            _ => None,
        };

        let mini_btn = |ui: &mut Ui, text: String, tip: &str| {
            let font = FontId::proportional(11.5);
            let g = ui.painter().layout_no_wrap(text.clone(), font.clone(), c.muted);
            let btn_size = egui::vec2(g.size().x + 14.0, 22.0);
            let (rect, resp) = ui.allocate_exact_size(btn_size, Sense::click());
            if ui.is_rect_visible(rect) {
                if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(6), c.hover);
                }
                let fg = if resp.hovered() { c.text } else { c.muted };
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font, fg);
            }
            resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip)
        };

        egui::Frame::new()
            .fill(c.code_bg)
            .stroke(Stroke::new(1.0, c.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("mermaid").family(FontFamily::Monospace).size(11.5).color(c.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if mini_btn(ui, format!("{} Copy", icon::COPY), "Copy Mermaid source").clicked() {
                            ui.ctx().copy_text(source.to_string());
                            self.copied_code = true;
                        }
                        let (toggle_glyph, toggle_label, toggle_tip) = if show_code {
                            (icon::BOOK_OPEN, "Diagram", "Show rendered diagram")
                        } else {
                            (icon::CODE, "Code", "Show Mermaid source")
                        };
                        if mini_btn(ui, format!("{toggle_glyph} {toggle_label}"), toggle_tip).clicked() {
                            show_code = !show_code;
                            ui.ctx().data_mut(|d| d.insert_temp(id, show_code));
                        }
                        if let Some((uri, bytes)) = &ready {
                            if mini_btn(ui, format!("{} Expand", icon::ARROW_SQUARE_OUT), "Open larger view").clicked() {
                                self.zoom_mermaid = Some((uri.clone(), bytes.clone()));
                            }
                        }
                    });
                });
                ui.add_space(6.0);

                if show_code {
                    let font = FontId::monospace(self.size * 0.86);
                    let mut job = LayoutJob::single_section(source.to_string(), TextFormat::simple(font, c.text));
                    if self.word_wrap {
                        job.wrap.max_width = ui.available_width().max(1.0);
                        ui.add(egui::Label::new(job).wrap());
                    } else {
                        job.wrap.max_width = f32::INFINITY;
                        egui::ScrollArea::horizontal().id_salt(("mermaid_code", self.code_blocks)).show(ui, |ui| {
                            ui.add(egui::Label::new(job).extend());
                        });
                    }
                    return;
                }

                match state {
                    Some(crate::mermaid::DiagramState::Loading) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Rendering diagram…").size(12.5).color(c.muted));
                        });
                    }
                    Some(crate::mermaid::DiagramState::Ready { uri, bytes }) => {
                        let max_w = ui.available_width().max(1.0);
                        let resp = ui.add(
                            egui::Image::from_bytes(uri.clone(), bytes.clone())
                                .fit_to_original_size(1.0)
                                .max_width(max_w)
                                .corner_radius(CornerRadius::same(6))
                                .sense(Sense::click()),
                        );
                        if resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Click to expand")
                            .clicked()
                        {
                            self.zoom_mermaid = Some((uri, bytes));
                        }
                    }
                    Some(crate::mermaid::DiagramState::Failed(err)) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("{}  {err}", icon::WARNING_CIRCLE)).size(12.0).color(c.danger));
                        });
                        ui.add_space(4.0);
                        let rt = RichText::new(source).family(FontFamily::Monospace).size(self.size * 0.84).color(c.muted);
                        if self.word_wrap {
                            ui.add(egui::Label::new(rt).wrap());
                        } else {
                            egui::ScrollArea::horizontal().id_salt(("mermaid_err_code", self.code_blocks)).show(ui, |ui| {
                                ui.add(egui::Label::new(rt).extend());
                            });
                        }
                    }
                    None => {}
                }
            });
        ui.add_space(self.size * 0.7);
    }

    fn table_ui(&mut self, ui: &mut Ui, table: Table) {
        self.tables += 1;
        let size = self.size;
        let c = self.c;
        let mut clicked = None;
        egui::Frame::new()
            .stroke(Stroke::new(1.0, c.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt(("md_table_scroll", self.tables))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Grid::new(("md_table", self.tables))
                            .striped(true)
                            .spacing([24.0, 8.0])
                            .show(ui, |ui| {
                                for (r, row) in table.rows.iter().enumerate() {
                                    for cell in row {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 0.0;
                                            for span in cell {
                                                if let Some(url) = span_ui(
                                                    ui,
                                                    span,
                                                    size * 0.95,
                                                    r == 0,
                                                    false,
                                                    &c,
                                                    &self.find_query,
                                                    self.find_active,
                                                    self.find_jump,
                                                    &mut self.find_count,
                                                ) {
                                                    clicked = Some(url);
                                                }
                                            }
                                        });
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            });
        if clicked.is_some() {
            self.clicked = clicked;
        }
        ui.add_space(self.size * 0.7);
    }
}

#[allow(clippy::too_many_arguments)]
fn span_ui(
    ui: &mut Ui,
    span: &Span,
    size: f32,
    heading: bool,
    quote: bool,
    c: &Palette,
    find_query: &str,
    find_active: usize,
    find_jump: bool,
    find_count: &mut usize,
) -> Option<String> {
    let style_text = |text: &str, bg_override: Option<Color32>| {
        let st = &span.style;
        let mut rt = RichText::new(text).size(size);
        if heading || st.strong {
            rt = rt.family(theme::semibold());
        }
        if heading {
            rt = rt.color(c.yellow);
        }
        if st.emph || quote {
            rt = rt.italics();
        }
        if quote {
            rt = rt.color(c.gray);
        }
        if st.strike {
            rt = rt.strikethrough();
        }
        if let Some(color) = st.color {
            rt = rt.color(color);
        }
        if st.code {
            rt = rt.family(FontFamily::Monospace).size(size * 0.86).color(c.green).background_color(c.code_bg);
        }
        if let Some(bg) = bg_override {
            rt = rt.background_color(bg);
        }
        rt
    };
    let st = &span.style;
    if let Some(nth) = st.task {
        let rt = style_text(&span.text, None);
        let tick = ui.add(egui::Label::new(rt).sense(egui::Sense::click()));
        let tip = "Tick or untick";
        return tick.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked().then(|| format!("task:{nth}"));
    }

    let matches = crate::app::find_matches(&span.text, find_query);
    if matches.is_empty() {
        let rt = style_text(&span.text, None);
        return match &st.link {
            Some(url) => {
                let hover = url.strip_prefix("wiki:").unwrap_or(url);
                ui.link(rt.color(c.blue)).on_hover_text(hover).clicked().then(|| url.clone())
            }
            None => {
                ui.label(rt);
                None
            }
        };
    }

    let active_bg = c.orange.gamma_multiply(0.55);
    let other_bg = c.yellow.gamma_multiply(0.30);
    let mut clicked = None;
    let mut cursor = 0;
    let mut emit = |ui: &mut Ui, slice: &str, bg: Option<Color32>, scroll: bool| {
        if slice.is_empty() {
            return;
        }
        let rt = style_text(slice, bg);
        let resp = match &st.link {
            Some(url) => {
                let hover = url.strip_prefix("wiki:").unwrap_or(url);
                let resp = ui.link(rt.color(c.blue)).on_hover_text(hover);
                if resp.clicked() {
                    clicked = Some(url.clone());
                }
                resp
            }
            None => ui.label(rt),
        };
        if scroll {
            resp.scroll_to_me(Some(Align::Center));
        }
    };
    for (s, e) in matches {
        emit(ui, &span.text[cursor..s], None, false);
        let is_active = *find_count == find_active;
        emit(ui, &span.text[s..e], Some(if is_active { active_bg } else { other_bg }), find_jump && is_active);
        *find_count += 1;
        cursor = e;
    }
    emit(ui, &span.text[cursor..], None, false);
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_lines() {
        assert_eq!(image_line("![](.attachments/a.png)"), Some(".attachments/a.png"));
        assert_eq!(image_line("  ![photo](b c.jpg)\n"), Some("b c.jpg"));
        assert_eq!(image_line("see ![x](a.png)"), None);
        assert_eq!(image_line("![x](a.png) and text"), None);
        assert_eq!(image_line("![x]()"), None);
        let yt = "https://youtu.be/dQw4w9WgXcQ";
        assert_eq!(video_line(&format!(" {yt}\n")), Some(yt));
        assert_eq!(video_line(&format!("<{yt}>")), Some(yt));
        assert_eq!(video_line(&format!("[A song]({yt})")), Some(yt));
        assert_eq!(video_line(&format!("watch {yt}")), None);
        assert_eq!(video_line("https://example.com"), None);
    }

    #[test]
    fn colored_text_in_the_editor() {
        let src = r#"a <span style="color: red">b **c**</span> d"#;
        let job = highlight(src, &Visuals::dark(), 14.0, &|_| 0.0);
        assert_eq!(job.text, src);
        let red = colors(&Visuals::dark()).red;
        let at = |needle: &str| {
            let b = src.find(needle).unwrap();
            let b = egui::text::ByteIndex(b);
            job.sections.iter().find(|s| s.byte_range.contains(&b)).unwrap().format.color
        };
        assert_eq!(at("b "), red);
        assert_eq!(at("c*"), red);
        assert_ne!(at(" d"), red);
    }

    #[test]
    fn highlighting_keeps_every_byte() {
        let src = "# Title **x**\n- [ ] task with `code` and [[Link|alias]]\n> quote *em*\n```rust\nlet a = 1;\n```\n1. [md](http://x) ![](a.png) #tag ~~gone~~ é**ü**\n![](b.png)\r\n  ![x](c d.jpg)\n**unclosed and [broken\n";
        let job = highlight(src, &Visuals::dark(), 14.0, &|_| 120.0);
        assert_eq!(job.text, src);
    }

    #[test]
    fn highlights_matches_in_layout_job() {
        let src = "Hello world, **hello** again!";
        let visuals = Visuals::dark();
        let mut job = highlight(src, &visuals, 14.0, &|_| 0.0);
        let matches = crate::app::find_matches(src, "hello");
        assert_eq!(matches.len(), 2);
        highlight_matches(&mut job, &matches, 1, &visuals);
        assert_eq!(job.text, src);

        // Verify continuous coverage across 0..src.len() with no gaps or overlaps.
        let mut pos = 0;
        for sec in &job.sections {
            assert_eq!(sec.byte_range.start.0, pos);
            assert!(sec.byte_range.end.0 > sec.byte_range.start.0);
            pos = sec.byte_range.end.0;
        }
        assert_eq!(pos, src.len());

        let c = colors(&visuals);
        let bg_at = |byte: usize| {
            let idx = ByteIndex(byte);
            job.sections.iter().find(|s| s.byte_range.contains(&idx)).unwrap().format.background
        };
        assert_eq!(bg_at(matches[0].0), c.yellow.gamma_multiply(0.30));
        assert_eq!(bg_at(matches[1].0), c.orange.gamma_multiply(0.55));
    }

    #[test]
    fn extracts_headings_skipping_front_matter_and_code() {
        let src = "---\n# not a heading\ntags: [a]\n---\n# Title #\nBody\n```bash\n# comment\n```\n## Sub section\n### Detail";
        let hs = headings(src);
        assert_eq!(hs.len(), 3);
        assert_eq!((hs[0].level, hs[0].title.as_str(), hs[0].index), (1, "Title", 0));
        assert_eq!((hs[1].level, hs[1].title.as_str(), hs[1].index), (2, "Sub section", 1));
        assert_eq!((hs[2].level, hs[2].title.as_str(), hs[2].index), (3, "Detail", 2));
        assert!(src[hs[0].byte_offset..].starts_with("# Title"));
        assert!(src[hs[1].byte_offset..].starts_with("## Sub section"));
    }
}

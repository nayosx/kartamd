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
    let mut marker: Option<char> = None;
    let mut count = 0usize;
    for ch in t.chars() {
        if ch.is_whitespace() {
            continue;
        }
        match marker {
            None if matches!(ch, '-' | '*' | '_') => {
                marker = Some(ch);
                count = 1;
            }
            Some(m) if ch == m => count += 1,
            _ => return false,
        }
    }
    count >= 3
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
    pub editing_since: Option<std::time::Instant>,
}

/// Payload for opening the Mermaid zoom modal: `(uri, svg_bytes, parsed_size)`.
pub type MermaidZoom = (String, std::sync::Arc<[u8]>, Option<[f32; 2]>);

/// Side effects and metadata produced by rendering the preview.
#[derive(Default)]
pub struct PreviewOutput {
    pub clicked: Option<String>,
    pub copied_code: bool,
    pub find_count: usize,
    pub zoom_mermaid: Option<MermaidZoom>,
    pub zoom_image: Option<(String, String)>,
    pub loaded_images: Vec<String>,
}

/// Single-document cache for parsed Markdown preview blocks, syntax-highlighted code
/// jobs/galleys, and resolved local image paths. Strictly bounded to the currently open note.
#[derive(Default)]
pub struct PreviewCache {
    note_rel: String,
    source: String,
    blocks: Vec<PreviewBlock>,
    code_jobs_key: Option<(theme::ThemeName, bool, u32)>,
    code_jobs: Vec<Option<LayoutJob>>,
    code_galleys_key: Option<(theme::ThemeName, bool, u32, bool, u32, u32)>,
    code_galleys: Vec<Option<std::sync::Arc<egui::Galley>>>,
    vault_gen: Option<u64>,
    image_paths: std::collections::HashMap<String, Option<(std::path::PathBuf, String, String)>>,
}

impl PreviewCache {
    pub fn clear(&mut self) {
        self.note_rel.clear();
        self.source.clear();
        self.blocks.clear();
        self.code_jobs_key = None;
        self.code_jobs.clear();
        self.code_galleys_key = None;
        self.code_galleys.clear();
        self.vault_gen = None;
        self.image_paths.clear();
    }

    fn ensure_parsed(&mut self, note_rel: &str, src: &str) -> bool {
        if self.note_rel == note_rel && self.source == src {
            return false;
        }
        self.note_rel = note_rel.to_string();
        self.source = src.to_string();
        self.blocks = parse_preview_blocks(src);
        self.code_jobs_key = None;
        self.code_jobs.clear();
        self.code_galleys_key = None;
        self.code_galleys.clear();
        self.image_paths.clear();
        self.vault_gen = None;
        true
    }
}

/// Renders markdown using `cache` so unchanged documents skip reparsing and code
/// re-highlighting across frames.
#[allow(clippy::too_many_arguments)]
pub fn preview_cached(
    ui: &mut Ui,
    cache: &mut PreviewCache,
    src: &str,
    size: f32,
    images: &Images,
    vault_gen: u64,
    preview_opts: PreviewOptions<'_>,
) -> PreviewOutput {
    cache.ensure_parsed(images.note_rel, src);
    let c = colors(ui.visuals());
    let dark = ui.visuals().dark_mode;
    let cur_theme = theme::current();
    let code_key = (cur_theme, dark, size.to_bits());
    if cache.code_jobs_key != Some(code_key) {
        cache.code_jobs_key = Some(code_key);
        cache.code_jobs = vec![None; cache.blocks.len()];
        cache.code_galleys_key = None;
        cache.code_galleys.clear();
    }
    let ppp = ui.ctx().pixels_per_point();
    let q_wrap_w = if preview_opts.word_wrap {
        ((ui.available_width().max(1.0) / 4.0).round() * 4.0).to_bits()
    } else {
        f32::INFINITY.to_bits()
    };
    let galley_key = (cur_theme, dark, size.to_bits(), preview_opts.word_wrap, q_wrap_w, ppp.to_bits());
    if cache.code_galleys_key != Some(galley_key) {
        cache.code_galleys_key = Some(galley_key);
        cache.code_galleys = vec![None; cache.blocks.len()];
    }
    if cache.vault_gen != Some(vault_gen) {
        cache.vault_gen = Some(vault_gen);
        cache.image_paths.clear();
    }

    ui.spacing_mut().item_spacing.y = 4.0;
    let mut out = PreviewOutput::default();
    let mut find_count = 0usize;
    let font = FontId::monospace(size * 0.86);

    for (bi, block) in cache.blocks.iter().enumerate() {
        match block {
            PreviewBlock::SpacePx(px) => ui.add_space(*px),
            PreviewBlock::SpaceScale(s) => ui.add_space(size * *s),
            PreviewBlock::HLine => {
                let r = ui.available_rect_before_wrap();
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, c.border));
            }
            PreviewBlock::Rich { spans, bullet, heading, heading_idx, quote, list_depth } => {
                let list_indent = *list_depth as f32 * 22.0;
                let indent = list_indent + *quote as f32 * 16.0;
                let text_size = heading.map_or(size, |h| size * HEADING_SCALE[h - 1]);
                let is_heading = heading.is_some();
                let mut clicked = None;
                let resp = ui.horizontal(|ui| {
                    ui.add_space(indent);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.spacing_mut().item_spacing.y = text_size * 0.3;
                        if let Some(b) = bullet.as_deref().filter(|b| !b.is_empty()) {
                            ui.label(RichText::new(b).size(text_size).color(c.orange));
                        }
                        for span in spans {
                            if let Some(url) = span_ui(
                                ui,
                                span,
                                text_size,
                                is_heading,
                                *quote > 0,
                                &c,
                                preview_opts.find_query,
                                preview_opts.find_active,
                                preview_opts.find_jump,
                                &mut find_count,
                            ) {
                                clicked = Some(url);
                            }
                        }
                    });
                });
                let rect = resp.response.rect;
                for q in 0..*quote {
                    let x = rect.left() + list_indent + q as f32 * 16.0 + 3.0;
                    ui.painter().vline(x, rect.y_range(), Stroke::new(3.0, c.gray.gamma_multiply(0.6)));
                }
                if clicked.is_some() {
                    out.clicked = clicked;
                }
                if is_heading && preview_opts.jump_heading == Some(*heading_idx) {
                    ui.scroll_to_rect(rect, Some(Align::TOP));
                }
            }
            PreviewBlock::Code { lang, code, block_idx } => {
                if preview_opts.render_mermaid && lang.eq_ignore_ascii_case("mermaid") {
                    render_mermaid_block(ui, code, images.note_rel, *block_idx, size, &c, &preview_opts, &mut out);
                } else {
                    if cache.code_jobs.get(bi).is_none_or(Option::is_none) {
                        let job = crate::syntax::highlight_code(code, lang, font.clone(), &c);
                        if bi < cache.code_jobs.len() {
                            cache.code_jobs[bi] = Some(job);
                        }
                    }
                    let base_job = cache.code_jobs[bi].as_ref().unwrap();
                    let galley_slot = &mut cache.code_galleys[bi];
                    render_code_block(
                        ui,
                        lang,
                        code,
                        base_job,
                        galley_slot,
                        *block_idx,
                        size,
                        &c,
                        &preview_opts,
                        &mut find_count,
                        &mut out,
                    );
                }
            }
            PreviewBlock::Table { rows, table_idx } => {
                let mut clicked = None;
                egui::Frame::new()
                    .stroke(Stroke::new(1.0, c.border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt(("md_table_scroll", *table_idx))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                egui::Grid::new(("md_table", *table_idx))
                                    .striped(true)
                                    .spacing([24.0, 8.0])
                                    .show(ui, |ui| {
                                        for (r, row) in rows.iter().enumerate() {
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
                                                            preview_opts.find_query,
                                                            preview_opts.find_active,
                                                            preview_opts.find_jump,
                                                            &mut find_count,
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
                    out.clicked = clicked;
                }
                ui.add_space(size * 0.7);
            }
            PreviewBlock::Image { url } => {
                if crate::youtube::video_id(url).is_some() {
                    render_video(ui, url, None, size, &c, &mut out);
                    continue;
                }
                let resolved = cache.image_paths.entry(url.clone()).or_insert_with(|| {
                    let path = scrap_core::attachments::resolve(images.note_rel, url).map(|rel| images.root.join(rel))?;
                    if !path.exists() {
                        return None;
                    }
                    let uri = crate::attach::file_uri(&path);
                    let title = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Image".into());
                    Some((path, uri, title))
                });
                match resolved {
                    Some((_, uri, title)) => {
                        out.loaded_images.push(uri.clone());
                        ui.add_space(4.0);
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
                            out.zoom_image = Some((title.clone(), uri.clone()));
                        }
                        ui.add_space(size * 0.6);
                    }
                    None => {
                        let label = format!("{}  {}", icon::IMAGE, url.rsplit('/').next().unwrap_or(url));
                        let resp = ui.link(RichText::new(label).size(size * 0.9));
                        if resp.on_hover_text(url).clicked() && url.contains("://") {
                            out.clicked = Some(url.clone());
                        }
                    }
                }
            }
            PreviewBlock::Video { url, title } => {
                render_video(ui, url, title.as_deref(), size, &c, &mut out);
            }
        }
    }
    out.find_count = find_count;
    out
}

/// Renders markdown without reusing a persistent cache.
#[allow(dead_code)]
pub fn preview(ui: &mut Ui, src: &str, size: f32, images: &Images, preview_opts: PreviewOptions<'_>) -> PreviewOutput {
    let mut cache = PreviewCache::default();
    preview_cached(ui, &mut cache, src, size, images, 0, preview_opts)
}

#[derive(Clone, Default)]
struct SpanStyle {
    strong: bool,
    emph: bool,
    strike: bool,
    code: bool,
    link: Option<String>,
    /// Semantic colour string from `<span style="color: ...">` resolved against the active palette at render time.
    color_name: Option<String>,
    /// A checklist box: its index among the note's checklist items, to tick it on click.
    task: Option<usize>,
    /// Checklist item is done (muted colour).
    task_done: bool,
}

#[derive(Clone)]
struct Span {
    text: String,
    style: SpanStyle,
}

#[derive(Clone)]
enum PreviewBlock {
    SpacePx(f32),
    SpaceScale(f32),
    HLine,
    Rich {
        spans: Vec<Span>,
        bullet: Option<String>,
        heading: Option<usize>,
        heading_idx: usize,
        quote: usize,
        list_depth: usize,
    },
    Code {
        lang: String,
        code: String,
        block_idx: usize,
    },
    Table {
        rows: Vec<Vec<Vec<Span>>>,
        table_idx: usize,
    },
    Image {
        url: String,
    },
    Video {
        url: String,
        title: Option<String>,
    },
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
struct TableData {
    rows: Vec<Vec<Vec<Span>>>,
    row: Vec<Vec<Span>>,
}

struct BlockBuilder {
    blocks: Vec<PreviewBlock>,
    spans: Vec<Span>,
    style: SpanStyle,
    stack: Vec<Open>,
    lists: Vec<Option<u64>>,
    quote: usize,
    bullet: Option<String>,
    heading: Option<usize>,
    heading_count: usize,
    code: Option<(String, String)>,
    code_blocks: usize,
    table: Option<TableData>,
    skip: usize,
    tables: usize,
    spans_open: Vec<Option<String>>,
    tasks: usize,
}

impl BlockBuilder {
    fn new() -> Self {
        BlockBuilder {
            blocks: Vec::new(),
            spans: Vec::new(),
            style: SpanStyle::default(),
            stack: Vec::new(),
            lists: Vec::new(),
            quote: 0,
            bullet: None,
            heading: None,
            heading_count: 0,
            code: None,
            code_blocks: 0,
            table: None,
            skip: 0,
            tables: 0,
            spans_open: Vec::new(),
            tasks: 0,
        }
    }

    fn span_html(&mut self, html: &str) -> bool {
        let html = html.trim();
        if html.eq_ignore_ascii_case(scrap_core::colors::CLOSE) {
            if let Some(previous) = self.spans_open.pop() {
                self.style.color_name = previous;
            }
            return true;
        }
        match scrap_core::colors::span_tag(html) {
            Some((len, color)) if len == html.len() => {
                self.spans_open.push(self.style.color_name.clone());
                if let Some(color) = color {
                    self.style.color_name = Some(color.to_string());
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

    fn flush(&mut self) {
        if self.table.is_some() {
            return;
        }
        let bullet = self.bullet.take();
        if self.spans.is_empty() && bullet.as_deref().is_none_or(str::is_empty) {
            return;
        }
        let spans = std::mem::take(&mut self.spans);
        self.blocks.push(PreviewBlock::Rich {
            spans,
            bullet,
            heading: self.heading,
            heading_idx: self.heading_count,
            quote: self.quote,
            list_depth: self.lists.len().saturating_sub(1),
        });
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(_) => self.end(),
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
                self.flush();
                self.blocks.push(PreviewBlock::SpaceScale(0.4));
                self.blocks.push(PreviewBlock::HLine);
                self.blocks.push(PreviewBlock::SpaceScale(0.6));
            }
            Event::TaskListMarker(done) => {
                if self.skip == 0 {
                    if !self.bullet.as_deref().is_some_and(|b| b.starts_with(|c: char| c.is_ascii_digit())) {
                        self.bullet = Some(String::new());
                    }
                    let glyph = if done { icon::CHECK_SQUARE } else { icon::SQUARE };
                    let style = SpanStyle { task: Some(self.tasks), task_done: done, ..SpanStyle::default() };
                    self.tasks += 1;
                    self.spans.push(Span { text: format!("{glyph}  "), style });
                    if done {
                        self.style.strike = true;
                        self.style.task_done = true;
                    }
                }
            }
            Event::FootnoteReference(t) => self.push(&format!("[^{t}]")),
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        let open = match tag {
            Tag::Paragraph => Open::Para,
            Tag::Heading { level, .. } => {
                self.flush();
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                self.heading = Some(level);
                self.blocks.push(PreviewBlock::SpaceScale(if level <= 2 { 0.9 } else { 0.6 }));
                Open::Heading(level)
            }
            Tag::BlockQuote(..) => {
                self.flush();
                self.quote += 1;
                Open::Quote
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
                Open::Code
            }
            Tag::List(start) => {
                self.flush();
                self.lists.push(start);
                Open::List
            }
            Tag::Item => {
                self.flush();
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
                self.flush();
                self.skip += 1;
                Open::Image(dest_url.to_string())
            }
            Tag::Table(_) => {
                self.flush();
                self.table = Some(TableData::default());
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

    fn end(&mut self) {
        match self.stack.pop() {
            Some(Open::Para) => {
                if let Some((url, title)) = self.video_paragraph() {
                    self.spans.clear();
                    self.blocks.push(PreviewBlock::Video { url, title });
                    return;
                }
                self.flush();
                if self.lists.is_empty() {
                    self.blocks.push(PreviewBlock::SpaceScale(0.7));
                } else {
                    self.blocks.push(PreviewBlock::SpacePx(2.0));
                }
            }
            Some(Open::Heading(level)) => {
                self.flush();
                self.heading_count += 1;
                self.heading = None;
                if level <= 2 {
                    self.blocks.push(PreviewBlock::SpacePx(4.0));
                    self.blocks.push(PreviewBlock::HLine);
                }
                self.blocks.push(PreviewBlock::SpaceScale(0.45));
            }
            Some(Open::Quote) => {
                self.flush();
                self.quote = self.quote.saturating_sub(1);
            }
            Some(Open::List) => {
                self.flush();
                self.lists.pop();
                if self.lists.is_empty() {
                    self.blocks.push(PreviewBlock::SpaceScale(0.6));
                }
            }
            Some(Open::Item) => {
                self.flush();
                self.style.strike = false;
                self.style.task_done = false;
                self.style.color_name = None;
            }
            Some(Open::Code) => {
                self.code_blocks += 1;
                let (lang, code) = self.code.take().unwrap_or_default();
                let trimmed = code.trim_end_matches('\n').to_string();
                self.blocks.push(PreviewBlock::Code { lang, code: trimmed, block_idx: self.code_blocks });
            }
            Some(Open::Emph) => self.style.emph = false,
            Some(Open::Strong) => self.style.strong = false,
            Some(Open::Strike) => self.style.strike = false,
            Some(Open::Link) => self.style.link = None,
            Some(Open::Image(url)) => {
                self.skip = self.skip.saturating_sub(1);
                self.blocks.push(PreviewBlock::Image { url });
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
                    self.tables += 1;
                    self.blocks.push(PreviewBlock::Table { rows: t.rows, table_idx: self.tables });
                }
            }
            Some(Open::Skip) => self.skip = self.skip.saturating_sub(1),
            _ => {}
        }
    }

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
}

fn parse_preview_blocks(src: &str) -> Vec<PreviewBlock> {
    let md = wikilinks_to_md(src, LinkStyle::AngleBrackets);
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut builder = BlockBuilder::new();
    for event in Parser::new_ext(&md, opts) {
        builder.event(event);
    }
    builder.flush();
    builder.blocks
}

fn render_video(ui: &mut Ui, url: &str, title: Option<&str>, size: f32, c: &Palette, out: &mut PreviewOutput) {
    let Some(id) = crate::youtube::video_id(url) else { return };
    ui.add_space(4.0);
    let (clicked, thumb) = crate::youtube::card(ui, url, id);
    if let Some(uri) = thumb {
        out.loaded_images.push(uri);
    }
    if clicked {
        out.clicked = Some(url.to_string());
    }
    if let Some(title) = title {
        ui.add_space(2.0);
        ui.label(RichText::new(title).size(size * 0.9).color(c.muted));
    }
    ui.add_space(size * 0.7);
}

#[allow(clippy::too_many_arguments)]
fn render_code_block(
    ui: &mut Ui,
    lang: &str,
    trimmed: &str,
    base_job: &LayoutJob,
    cached_galley: &mut Option<std::sync::Arc<egui::Galley>>,
    block_idx: usize,
    size: f32,
    c: &Palette,
    opts: &PreviewOptions<'_>,
    find_count: &mut usize,
    out: &mut PreviewOutput,
) {
    let matches = if opts.find_query.is_empty() {
        Vec::new()
    } else {
        crate::app::find_matches(trimmed, opts.find_query)
    };
    let block_start = *find_count;
    let active_in_block =
        opts.find_jump && opts.find_active >= block_start && opts.find_active < block_start + matches.len();
    *find_count += matches.len();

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
                        out.copied_code = true;
                    }
                });
            });
            ui.add_space(4.0);
            if opts.find_query.is_empty() {
                let galley = cached_galley.get_or_insert_with(|| {
                    let mut job = base_job.clone();
                    job.wrap.max_width = if opts.word_wrap { ui.available_width().max(1.0) } else { f32::INFINITY };
                    ui.fonts_mut(|f| f.layout_job(job))
                });
                let galley = std::sync::Arc::clone(galley);
                if opts.word_wrap {
                    ui.add(egui::Label::new(galley).wrap());
                } else {
                    egui::ScrollArea::horizontal().id_salt(("code_block", block_idx)).show(ui, |ui| {
                        ui.add(egui::Label::new(galley).extend());
                    });
                }
            } else {
                let mut job = base_job.clone();
                if !matches.is_empty() {
                    let local_active = if opts.find_active >= block_start {
                        opts.find_active - block_start
                    } else {
                        usize::MAX
                    };
                    highlight_matches(&mut job, &matches, local_active, ui.visuals());
                }
                if opts.word_wrap {
                    job.wrap.max_width = ui.available_width().max(1.0);
                    ui.add(egui::Label::new(job).wrap());
                } else {
                    job.wrap.max_width = f32::INFINITY;
                    egui::ScrollArea::horizontal().id_salt(("code_block", block_idx)).show(ui, |ui| {
                        ui.add(egui::Label::new(job).extend());
                    });
                }
            }
        });
    if active_in_block {
        resp.response.scroll_to_me(Some(Align::Center));
    }
    ui.add_space(size * 0.7);
}

#[allow(clippy::too_many_arguments)]
fn render_mermaid_block(
    ui: &mut Ui,
    source: &str,
    note_rel: &str,
    block_idx: usize,
    size: f32,
    c: &Palette,
    opts: &PreviewOptions<'_>,
    out: &mut PreviewOutput,
) {
    let id = egui::Id::new(("mermaid_show_code", block_idx));
    let mut show_code: bool = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
    let visible = ui.is_rect_visible(ui.available_rect_before_wrap());
    let state = if show_code {
        None
    } else {
        Some(crate::mermaid::render_cached(
            ui.ctx(),
            crate::mermaid::RenderRequest {
                note_rel,
                block_idx,
                source,
                palette: c,
                dark: ui.visuals().dark_mode,
                editing_since: opts.editing_since,
                visible,
            },
        ))
    };
    let ready = match &state {
        Some(crate::mermaid::DiagramState::Ready { uri, bytes, size }) => Some((uri.clone(), bytes.clone(), *size)),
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
                        out.copied_code = true;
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
                    if let Some((uri, bytes, svg_size)) = &ready {
                        if mini_btn(ui, format!("{} Expand", icon::ARROW_SQUARE_OUT), "Open larger view").clicked() {
                            out.zoom_mermaid = Some((uri.clone(), bytes.clone(), *svg_size));
                        }
                    }
                });
            });
            ui.add_space(6.0);
            if show_code {
                let font = FontId::monospace(size * 0.86);
                let mut job = LayoutJob::single_section(source.to_string(), TextFormat::simple(font, c.text));
                if opts.word_wrap {
                    job.wrap.max_width = ui.available_width().max(1.0);
                    ui.add(egui::Label::new(job).wrap());
                } else {
                    job.wrap.max_width = f32::INFINITY;
                    egui::ScrollArea::horizontal().id_salt(("mermaid_code", block_idx)).show(ui, |ui| {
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
                Some(crate::mermaid::DiagramState::Ready { uri, bytes, size: svg_size }) => {
                    let max_w = ui.available_width().max(1.0);
                    if let Some([svg_w, svg_h]) = svg_size {
                        let scale_fit = (max_w / svg_w).min(1.0);
                        let display_size = egui::vec2((svg_w * scale_fit).max(1.0), (svg_h * scale_fit).max(1.0));
                        let (rect, resp) = ui.allocate_exact_size(display_size, Sense::click());
                        if ui.is_rect_visible(rect) {
                            let max_dim = svg_w.max(svg_h).max(1.0);
                            let desired = ui.ctx().pixels_per_point().clamp(1.0, 2.0);
                            let raster_scale = desired.min(crate::mermaid::MAX_INLINE_RASTER_PX / max_dim).max(0.25);
                            let hint = egui::load::SizeHint::Scale(raster_scale.into());
                            crate::mermaid::ensure_bytes_registered(ui.ctx(), &uri, &bytes);
                            match ui.ctx().try_load_texture(&uri, egui::TextureOptions::LINEAR, hint) {
                                Ok(egui::load::TexturePoll::Ready { texture }) => {
                                    egui::Image::from_texture(texture)
                                        .corner_radius(CornerRadius::same(6))
                                        .paint_at(ui, rect);
                                }
                                Ok(egui::load::TexturePoll::Pending { .. }) => {
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "Rendering diagram…",
                                        FontId::proportional(12.5),
                                        c.muted,
                                    );
                                    ui.ctx().request_repaint();
                                }
                                Err(err) => {
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        format!("{}  {err}", icon::WARNING_CIRCLE),
                                        FontId::proportional(12.0),
                                        c.danger,
                                    );
                                }
                            }
                        }
                        if resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("Click to expand")
                            .clicked()
                        {
                            out.zoom_mermaid = Some((uri, bytes, Some([svg_w, svg_h])));
                        }
                    } else {
                        crate::mermaid::ensure_bytes_registered(ui.ctx(), &uri, &bytes);
                        let resp = ui.add(
                            egui::Image::new(uri.clone())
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
                            out.zoom_mermaid = Some((uri, bytes, None));
                        }
                    }
                }
                Some(crate::mermaid::DiagramState::Failed(err)) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("{}  {err}", icon::WARNING_CIRCLE)).size(12.0).color(c.danger));
                    });
                    ui.add_space(4.0);
                    let rt = RichText::new(source).family(FontFamily::Monospace).size(size * 0.84).color(c.muted);
                    if opts.word_wrap {
                        ui.add(egui::Label::new(rt).wrap());
                    } else {
                        egui::ScrollArea::horizontal().id_salt(("mermaid_err_code", block_idx)).show(ui, |ui| {
                            ui.add(egui::Label::new(rt).extend());
                        });
                    }
                }
                None => {}
            }
        });
    ui.add_space(size * 0.7);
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
        if st.task.is_some() {
            let color = if st.task_done { c.accent } else { c.faint };
            rt = rt.color(color);
        } else if st.task_done {
            rt = rt.color(c.muted);
        }
        if let Some(color_name) = &st.color_name {
            if let Some(color) = c.text_color(color_name) {
                rt = rt.color(color);
            }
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

    let matches = if find_query.is_empty() {
        Vec::new()
    } else {
        crate::app::find_matches(&span.text, find_query)
    };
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

    #[test]
    fn is_rule_matches_without_allocating() {
        assert!(is_rule("---"));
        assert!(is_rule("***"));
        assert!(is_rule("___"));
        assert!(is_rule("- - -\n"));
        assert!(!is_rule("--"));
        assert!(!is_rule("---a"));
        assert!(!is_rule("abc"));
    }

    #[test]
    fn preview_cache_parses_all_blocks_and_reuses_on_same_source() {
        let src = "# Title\n\nHello **world** [[Other]]\n\n- [x] Done\n\n```rust\nlet x = 1;\n```\n\n```mermaid\nflowchart TD\nA-->B\n```\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n---\n\n![](.attachments/pic.png)\n";
        let mut cache = PreviewCache::default();
        assert!(cache.ensure_parsed("note.md", src));
        assert!(!cache.ensure_parsed("note.md", src));
        assert!(cache.blocks.iter().any(|b| matches!(b, PreviewBlock::Code { lang, .. } if lang == "rust")));
        assert!(cache.blocks.iter().any(|b| matches!(b, PreviewBlock::Code { lang, .. } if lang == "mermaid")));
        assert!(cache.blocks.iter().any(|b| matches!(b, PreviewBlock::Table { .. })));
        assert!(cache.blocks.iter().any(|b| matches!(b, PreviewBlock::HLine)));
        assert!(cache.blocks.iter().any(|b| matches!(b, PreviewBlock::Image { .. })));

        // Content change invalidates the cache.
        assert!(cache.ensure_parsed("note.md", "# Updated\n"));
        assert_eq!(cache.blocks.iter().filter(|b| matches!(b, PreviewBlock::Code { .. })).count(), 0);
    }

    #[test]
    fn preview_and_highlight_large_document_consistency() {
        let mut doc = String::with_capacity(30_000);
        doc.push_str("# Large Document\n\n");
        for i in 0..150 {
            doc.push_str(&format!(
                "## Section {i}\n\nParagraph {i} with **bold**, *italic*, `code`, and [[Note-{i}]]. \
                 Extra content to simulate a realistic long desktop engineering note with headings, \
                 links, formatting, and search terms repeated cleanly across paragraphs.\n\n"
            ));
        }
        assert!(doc.len() > 25_000);
        let blocks = parse_preview_blocks(&doc);
        let hs = headings(&doc);
        assert_eq!(hs.len(), 151);
        assert!(!blocks.is_empty());
        let job = highlight(&doc, &Visuals::dark(), 14.0, &|_| 0.0);
        assert_eq!(job.text, doc);
    }
}

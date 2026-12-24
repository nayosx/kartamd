//! The note body: markdown editor with formatting commands, and the rendered reader.

use crate::app::{Action, App, View};
use crate::format;
use crate::layout::centered;
use crate::markdown;
use crate::theme;
use crate::youtube;
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
    CornerRadius, Frame, Id, Margin, ScrollArea, Stroke, TextBuffer, Ui,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, PartialEq, Eq)]
struct EditorLayoutKey {
    rel: String,
    dark: bool,
    theme: theme::ThemeName,
    font_size_bits: u32,
    wrap: bool,
    wrap_width_bits: u32,
    ppp_bits: u32,
    find_query: String,
    find_active: usize,
    pic_sig: u64,
}

pub(crate) struct EditorLayoutCache {
    key: EditorLayoutKey,
    galley: Arc<egui::Galley>,
}

fn pictures_signature(pictures: &HashMap<String, Picture>, width: f32) -> u64 {
    let mut keys: Vec<&String> = pictures.keys().collect();
    keys.sort();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for k in keys {
        k.hash(&mut h);
        pictures[k].fit(width).y.to_bits().hash(&mut h);
    }
    h.finish()
}

/// Formatting toolbar commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Undo,
    Redo,
    Heading,
    Bold,
    Italic,
    Strike,
    List,
    Checklist,
    Quote,
    WikiLink,
    Code,
    /// Colour the selection with a name from `scrap_core::colors::NAMES`, or remove it.
    Color(Option<&'static str>),
    /// Heading of level 1-6 (toggles).
    HeadingLevel(usize),
    NumberedList,
    Table,
    Rule,
    CodeBlock,
    Link,
    Footnote,
}

fn editor_id(rel: &str) -> Id {
    Id::new(("editor", rel))
}

pub(crate) fn forget_editor_state(ctx: &egui::Context, rel: &str) {
    let id = editor_id(rel);
    ctx.data_mut(|d| {
        d.remove::<TextEditState>(id);
        d.remove_temp::<TextEditState>(id);
    });
}

fn sorted(range: &CCursorRange) -> (usize, usize) {
    let (a, b) = (range.primary.index.0, range.secondary.index.0);
    (a.min(b), a.max(b))
}

impl App {
    /// Applies a toolbar command to the open note at its cursor or selection.
    pub(crate) fn format(&mut self, op: Op) {
        let Some(n) = &mut self.note else { return };
        let id = editor_id(&n.rel);
        let mut state = TextEditState::load(&self.ctx, id).unwrap_or_default();
        let end = n.text.chars().count();
        let range = state.cursor.char_range().unwrap_or_else(|| CCursorRange::one(CCursor::new(end)));
        let sel = sorted(&range);
        let mut undoer = state.undoer();
        let current = (range, n.text.clone());
        match op {
            Op::Undo | Op::Redo => {
                let step = if op == Op::Undo { undoer.undo(&current) } else { undoer.redo(&current) };
                let Some((r, text)) = step.cloned() else { return };
                n.text = text;
                state.cursor.set_char_range(Some(r));
            }
            _ => {
                let text = &n.text;
                let edit = match op {
                    Op::Heading => format::toggle_line_prefix(text, sel, "# "),
                    Op::Bold => format::wrap(text, sel, "**", "**"),
                    Op::Italic => format::wrap(text, sel, "*", "*"),
                    Op::Strike => format::wrap(text, sel, "~~", "~~"),
                    Op::List => format::toggle_line_prefix(text, sel, "- "),
                    Op::Checklist => format::toggle_line_prefix(text, sel, "- [ ] "),
                    Op::Quote => format::toggle_line_prefix(text, sel, "> "),
                    Op::WikiLink => format::wrap(text, sel, "[[", "]]"),
                    Op::Code => {
                        let multiline = text.chars().skip(sel.0).take(sel.1 - sel.0).any(|c| c == '\n');
                        if multiline {
                            format::wrap(text, sel, "```\n", "\n```")
                        } else {
                            format::wrap(text, sel, "`", "`")
                        }
                    }
                    Op::Color(name) => format::color(text, sel, name),
                    Op::HeadingLevel(level) => format::heading(text, sel, level),
                    Op::NumberedList => format::toggle_line_prefix(text, sel, "1. "),
                    Op::Table => format::insert_block(text, sel.1, format::TABLE),
                    Op::Rule => format::insert_block(text, sel.1, "---"),
                    Op::CodeBlock => format::wrap(text, sel, "```\n", "\n```"),
                    Op::Link => format::link(text, sel),
                    Op::Footnote => format::footnote(text, sel),
                    Op::Undo | Op::Redo => unreachable!(),
                };
                undoer.add_undo(&current);
                n.text = edit.text;
                let (a, b) = edit.selection;
                state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
            }
        }
        n.edited = Some(Instant::now());
        n.touch();
        state.set_undoer(undoer);
        state.store(&self.ctx, id);
        self.focus_editor = true;
    }

    /// Whether undo and redo are available in the open note's editor.
    pub(crate) fn undo_state(&self) -> (bool, bool) {
        let Some(n) = &self.note else { return (false, false) };
        let Some(state) = TextEditState::load(&self.ctx, editor_id(&n.rel)) else { return (false, false) };
        let end = n.text.chars().count();
        let range = state.cursor.char_range().unwrap_or_else(|| CCursorRange::one(CCursor::new(end)));
        let current = (range, n.text.clone());
        let undoer = state.undoer();
        (undoer.has_undo(&current), undoer.has_redo(&current))
    }

    /// Puts the open note's cursor at the end of its text (and focuses the editor).
    pub(crate) fn cursor_to_end(&mut self) {
        let Some(n) = &self.note else { return };
        let id = editor_id(&n.rel);
        let mut state = TextEditState::load(&self.ctx, id).unwrap_or_default();
        let end = n.text.chars().count();
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(end))));
        state.store(&self.ctx, id);
        self.focus_editor = true;
    }

    /// Saves `old_text` in the editor's undo stack and updates the cursor selection.
    pub(crate) fn push_undo_snapshot(&self, rel: &str, old_text: String, cursor: (usize, usize)) {
        let id = editor_id(rel);
        let mut state = TextEditState::load(&self.ctx, id).unwrap_or_default();
        let mut undoer = state.undoer();
        let prev_range = state.cursor.char_range().unwrap_or_else(|| CCursorRange::one(CCursor::new(cursor.0)));
        undoer.add_undo(&(prev_range, old_text));
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(cursor.0), CCursor::new(cursor.1))));
        state.set_undoer(undoer);
        state.store(&self.ctx, id);
    }

    /// Inserts a paragraph (such as an image) at the cursor, or at the end.
    pub(crate) fn insert_block(&mut self, block: &str) {
        let Some(n) = &mut self.note else { return };
        let id = editor_id(&n.rel);
        let mut state = TextEditState::load(&self.ctx, id).unwrap_or_default();
        let end = n.text.chars().count();
        let at = state.cursor.char_range().map_or(end, |r| sorted(&r).1);
        let mut undoer = state.undoer();
        undoer.add_undo(&(CCursorRange::one(CCursor::new(at)), n.text.clone()));
        let edit = format::insert_block(&n.text, at, block);
        n.text = edit.text;
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(edit.selection.0))));
        state.set_undoer(undoer);
        state.store(&self.ctx, id);
        n.edited = Some(Instant::now());
        n.touch();
        self.focus_editor = true;
    }

    pub(crate) fn note_body(&mut self, ui: &mut Ui) {
        match self.s.view {
            View::Edit => {
                self.editor_ui(ui, None);
            }
            View::Preview => {
                self.preview_ui(ui, None);
            }
            View::Split => {
                let p = theme::palette(ui.ctx());
                let jumping = self.jump_heading.is_some() || self.find.as_ref().is_some_and(|f| f.jump);
                let sync_ed = self.split_sync_target.and_then(|(to_pr, r)| (!to_pr).then_some(r * self.split_max.0));
                let sync_pr = self.split_sync_target.and_then(|(to_pr, r)| to_pr.then_some(r * self.split_max.1));
                self.split_sync_target = None;
                let mut ed_metrics = (0.0f32, 0.0f32);
                let mut pr_metrics = (0.0f32, 0.0f32);
                ui.columns(2, |cols| {
                    ed_metrics = self.editor_ui(&mut cols[0], sync_ed);
                    let r = cols[1].max_rect();
                    cols[1].painter().vline(r.left() - 4.0, r.y_range(), egui::Stroke::new(1.0, p.border));
                    pr_metrics = self.preview_ui(&mut cols[1], sync_pr);
                });
                self.split_max = (ed_metrics.1, pr_metrics.1);
                if !jumping && sync_ed.is_none() && sync_pr.is_none() {
                    let ed_delta = (ed_metrics.0 - self.split_scroll.0).abs();
                    let pr_delta = (pr_metrics.0 - self.split_scroll.1).abs();
                    if ed_delta > 1.0 && ed_delta >= pr_delta && ed_metrics.1 > 0.0 {
                        let ratio = (ed_metrics.0 / ed_metrics.1).clamp(0.0, 1.0);
                        self.split_sync_target = Some((true, ratio));
                    } else if pr_delta > 1.0 && pr_metrics.1 > 0.0 {
                        let ratio = (pr_metrics.0 / pr_metrics.1).clamp(0.0, 1.0);
                        self.split_sync_target = Some((false, ratio));
                    }
                }
                let next_ed = sync_ed.unwrap_or(ed_metrics.0);
                let next_pr = sync_pr.unwrap_or(pr_metrics.0);
                self.split_scroll = (next_ed, next_pr);
            }
        }
        self.jump_heading = None;
        if let Some(f) = &mut self.find {
            f.jump = false;
        }
    }

    fn editor_ui(&mut self, ui: &mut Ui, sync_scroll_y: Option<f32>) -> (f32, f32) {
        let size = self.s.font_size;
        let wrap = self.s.word_wrap;
        let readable = self.s.readable_width;
        let focus = std::mem::take(&mut self.focus_editor);
        let jump_heading = self.jump_heading.map(|(byte_off, _)| byte_off);
        let root = self.vault.as_ref().map(|v| v.root.clone());
        let modal_open = self.search.is_some() || self.dialog.is_some();
        let vault_ref = self.vault.as_ref();
        let layout_cache = &mut self.editor_layout;
        let active_find = self.find.as_mut();

        let Some(n) = &mut self.note else { return (0.0, 0.0) };
        let id = editor_id(&n.rel);
        let has_editor_focus = ui.ctx().memory(|m| m.has_focus(id));

        // Handle autocomplete navigation & acceptance BEFORE TextEdit consumes Arrow/Enter/Tab/Esc.
        let mut applied_completion = false;
        if has_editor_focus && !modal_open {
            if let Some(v) = vault_ref {
                let cur = TextEditState::load(ui.ctx(), id)
                    .and_then(|s| s.cursor.char_range())
                    .map(|r| r.primary.index.0);
                if let Some(cursor_char) = cur {
                    if let Some(trigger) = completion_trigger(&n.text, cursor_char) {
                        if self.complete_dismissed != Some(trigger.start_char) {
                            let cands = completion_candidates(&trigger, v);
                            if !cands.is_empty() {
                                self.complete_selected = self.complete_selected.min(cands.len() - 1);
                                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                                    self.complete_selected = (self.complete_selected + 1) % cands.len();
                                } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                                    self.complete_selected = if self.complete_selected == 0 {
                                        cands.len() - 1
                                    } else {
                                        self.complete_selected - 1
                                    };
                                } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                                    self.complete_dismissed = Some(trigger.start_char);
                                } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
                                    || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                                {
                                    let choice = &cands[self.complete_selected];
                                    let old = n.text.clone();
                                    let (new_text, new_cursor) = apply_completion(&n.text, &trigger, cursor_char, choice);
                                    n.text = new_text;
                                    n.edited = Some(Instant::now());
                                    n.touch();
                                    let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                                    let mut undoer = state.undoer();
                                    undoer.add_undo(&(CCursorRange::one(CCursor::new(cursor_char)), old));
                                    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(new_cursor))));
                                    state.set_undoer(undoer);
                                    state.store(ui.ctx(), id);
                                    self.complete_selected = 0;
                                    self.complete_dismissed = None;
                                    applied_completion = true;
                                }
                            }
                        }
                    } else {
                        self.complete_dismissed = None;
                        self.complete_selected = 0;
                    }
                }
            }
        }

        let (find_query, active, jump, matches): (String, usize, bool, &[ (usize, usize) ]) = match active_find {
            Some(f) => (f.query.clone(), f.current, f.jump, f.matches(&n.rel, n.rev, &n.text)),
            None => (String::new(), 0, false, &[]),
        };
        let pictures = root.map(|root| pictures(ui.ctx(), &root, &n.rel, &n.text)).unwrap_or_default();
        for pic in pictures.values() {
            if let Some(uri) = &pic.uri {
                self.loaded_image_uris.insert(uri.clone());
            }
        }
        let note_rel = n.rel.clone();
        let cur_theme = theme::current();
        let cur_ppp = ui.ctx().pixels_per_point();
        let mut follow = None;
        let mut popup_info: Option<(CompletionTrigger, usize, Vec<String>, egui::Pos2)> = None;
        let mut scroll = if wrap {
            ScrollArea::vertical().id_salt("editor").auto_shrink([false, false])
        } else {
            ScrollArea::both().id_salt("editor").auto_shrink([false, false])
        };
        if let Some(y) = sync_scroll_y {
            scroll = scroll.vertical_scroll_offset(y);
        }
        let scroll_out = scroll.show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(28, 20)).show(ui, |ui| {
                let mut render_editor = |ui: &mut Ui| {
                    let mut pic_width = crate::layout::READABLE_WIDTH;
                    let mut layouter = |ui: &Ui, text: &dyn TextBuffer, wrap_width: f32| {
                        pic_width = if wrap { wrap_width } else { crate::layout::READABLE_WIDTH };
                        let key = EditorLayoutKey {
                            rel: note_rel.clone(),
                            dark: ui.visuals().dark_mode,
                            theme: cur_theme,
                            font_size_bits: size.to_bits(),
                            wrap,
                            wrap_width_bits: if wrap { wrap_width.to_bits() } else { f32::INFINITY.to_bits() },
                            ppp_bits: cur_ppp.to_bits(),
                            find_query: find_query.clone(),
                            find_active: active,
                            pic_sig: pictures_signature(&pictures, pic_width),
                        };
                        if let Some(cached) = layout_cache.as_ref() {
                            if cached.key == key && cached.galley.text() == text.as_str() {
                                return Arc::clone(&cached.galley);
                            }
                        }
                        let room = |url: &str| pictures.get(url).map_or(0.0, |p| p.fit(pic_width).y + PICTURE_GAP);
                        let mut job = markdown::highlight(text.as_str(), ui.visuals(), size, &room);
                        if !matches.is_empty() {
                            markdown::highlight_matches(&mut job, matches, active, ui.visuals());
                        }
                        job.wrap.max_width = if wrap { wrap_width } else { f32::INFINITY };
                        let galley = ui.fonts_mut(|f| f.layout_job(job));
                        *layout_cache = Some(EditorLayoutCache { key, galley: Arc::clone(&galley) });
                        galley
                    };
                    let out = egui::TextEdit::multiline(&mut n.text)
                        .id(id)
                        .frame(Frame::NONE)
                        .margin(Margin::ZERO)
                        .lock_focus(true)
                        .desired_width(f32::INFINITY)
                        .min_size(egui::vec2(0.0, (ui.available_height() - 40.0).max(200.0)))
                        .layouter(&mut layouter)
                        .show(ui);
                    paint_pictures(ui, &out, &n.text, &pictures, size, pic_width);
                    if let Some(byte_off) = jump_heading {
                        let clamped = byte_off.min(n.text.len());
                        let c_idx = n.text[..clamped].chars().count();
                        let mut state = out.state.clone();
                        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(c_idx))));
                        state.store(ui.ctx(), id);
                        let pos = out.galley.pos_from_cursor(CCursor::new(c_idx));
                        let target = egui::Rect::from_min_size(
                            out.galley_pos + pos.min.to_vec2(),
                            pos.size().max(egui::vec2(40.0, size * 1.8)),
                        );
                        ui.scroll_to_rect(target, Some(egui::Align::TOP));
                    } else if jump {
                        if let Some(&(b_start, b_end)) = matches.get(active) {
                            let c_start = n.text[..b_start].chars().count();
                            let c_end = n.text[..b_end].chars().count();
                            let mut state = out.state.clone();
                            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(c_start), CCursor::new(c_end))));
                            state.store(ui.ctx(), id);
                            let pos = out.galley.pos_from_cursor(CCursor::new(c_start));
                            let target = egui::Rect::from_min_size(
                                out.galley_pos + pos.min.to_vec2(),
                                pos.size().max(egui::vec2(40.0, size * 1.6)),
                            );
                            ui.scroll_to_rect(target, Some(egui::Align::Center));
                        }
                    }
                    if out.response.changed() {
                        n.edited = Some(Instant::now());
                        n.touch();
                        // Enter in a list starts the next item (or ends the list on an empty one).
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.any());
                        if let Some(range) = out.cursor_range.filter(|_| enter) {
                            let cursor = range.primary.index.0;
                            let nl = n.text.char_indices().nth(cursor.saturating_sub(1)).map_or(n.text.len(), |(b, _)| b);
                            if let Some((text, at)) = scrap_core::lists::continue_list(&n.text, nl) {
                                let at = text[..at].chars().count();
                                n.text = text;
                                let mut state = out.state.clone();
                                state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
                                state.store(ui.ctx(), id);
                            }
                        }
                    }
                    if focus {
                        out.response.request_focus();
                    }
                    // Ctrl/Cmd+click follows the link under the cursor.
                    if out.response.clicked() && ui.input(|i| i.modifiers.command) {
                        if let Some(range) = out.cursor_range {
                            follow = markdown::link_at(&n.text, range.primary.index.0);
                        }
                    }
                    // Floating autocomplete popup anchored to the cursor.
                    if !applied_completion && !modal_open && out.response.has_focus() {
                        if let Some(range) = out.cursor_range {
                            let cur_char = range.primary.index.0;
                            if let Some(trigger) = completion_trigger(&n.text, cur_char) {
                                if self.complete_dismissed != Some(trigger.start_char) {
                                    let cands = vault_ref
                                        .map(|v| completion_candidates(&trigger, v))
                                        .unwrap_or_default();
                                    if !cands.is_empty() {
                                        let rect = out.galley.pos_from_cursor(range.primary);
                                        let anchor = out.galley_pos + egui::vec2(rect.left(), rect.bottom() + 4.0);
                                        popup_info = Some((trigger, cur_char, cands, anchor));
                                    }
                                }
                            }
                        }
                    }
                };
                if wrap && readable {
                    centered(ui, render_editor);
                } else {
                    render_editor(ui);
                }
            });
        });

        // Show autocomplete suggestions if active.
        if let Some((trigger, cur_char, cands, raw_anchor)) = popup_info {
            let p = theme::palette(ui.ctx());
            let bounds = ui.ctx().content_rect();
            let pos = egui::pos2(
                raw_anchor.x.clamp(bounds.left() + 8.0, (bounds.right() - 250.0).max(bounds.left() + 8.0)),
                raw_anchor.y.clamp(bounds.top() + 8.0, (bounds.bottom() - 220.0).max(bounds.top() + 8.0)),
            );
            let mut pick = None;
            let selected = self.complete_selected.min(cands.len() - 1);
            egui::Area::new("editor-autocomplete".into())
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(ui.ctx(), |ui| {
                    Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .shadow(ui.visuals().popup_shadow)
                        .inner_margin(Margin::same(4))
                        .show(ui, |ui| {
                            ui.set_min_width(200.0);
                            ui.set_max_width(300.0);
                            for (i, item) in cands.iter().enumerate() {
                                let glyph = if trigger.kind == CompletionKind::Wiki {
                                    theme::icon::FILE_TEXT
                                } else {
                                    theme::icon::HASH
                                };
                                let label = if trigger.kind == CompletionKind::Wiki {
                                    item.clone()
                                } else {
                                    format!("#{item}")
                                };
                                let mut row = crate::widgets::Row::new(glyph, &label);
                                row.selected = i == selected;
                                row.tint = Some(if trigger.kind == CompletionKind::Wiki { p.blue } else { p.aqua });
                                row.height = 26.0;
                                if crate::widgets::row(ui, row).clicked() {
                                    pick = Some(item.clone());
                                }
                            }
                        });
                });
            if let Some(choice) = pick {
                let old = n.text.clone();
                let (new_text, new_cursor) = apply_completion(&n.text, &trigger, cur_char, &choice);
                n.text = new_text;
                n.edited = Some(Instant::now());
                n.touch();
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                let mut undoer = state.undoer();
                undoer.add_undo(&(CCursorRange::one(CCursor::new(cur_char)), old));
                state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(new_cursor))));
                state.set_undoer(undoer);
                state.store(ui.ctx(), id);
                self.complete_selected = 0;
                self.complete_dismissed = None;
                self.focus_editor = true;
            }
        }

        if let Some(url) = follow {
            self.actions.push(Action::Link(url));
        }
        let max_y = (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
        (scroll_out.state.offset.y, max_y)
    }

    fn preview_ui(&mut self, ui: &mut Ui, sync_scroll_y: Option<f32>) -> (f32, f32) {
        let Some(n) = &self.note else { return (0.0, 0.0) };
        let Some(v) = &self.vault else { return (0.0, 0.0) };
        let images = markdown::Images { root: &v.root, note_rel: &n.rel };
        let size = self.s.font_size;
        let wrap = self.s.word_wrap;
        let readable = self.s.readable_width;
        let render_mermaid = self.s.render_mermaid;
        let jump_heading = self.jump_heading.map(|(_, idx)| idx);
        let (find_query, find_active, find_jump) = self
            .find
            .as_ref()
            .map_or(("", 0, false), |f| (f.query.as_str(), f.current, f.jump));
        let mut preview_out = markdown::PreviewOutput::default();
        let mut scroll = ScrollArea::vertical().id_salt("preview").auto_shrink([false, false]);
        if let Some(y) = sync_scroll_y {
            scroll = scroll.vertical_scroll_offset(y);
        }
        let scroll_out = scroll.show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(28, 22)).show(ui, |ui| {
                let mut render_preview = |ui: &mut Ui| {
                    if n.text.trim().is_empty() {
                        let p = theme::palette(ui.ctx());
                        ui.label(egui::RichText::new("This note is empty. Switch to Edit to start writing.").color(p.muted));
                    }
                    preview_out = markdown::preview_cached(
                        ui,
                        &mut self.preview_cache,
                        &n.text,
                        size,
                        &images,
                        v.generation,
                        markdown::PreviewOptions {
                            word_wrap: wrap,
                            render_mermaid,
                            find_query,
                            find_active,
                            find_jump,
                            jump_heading,
                            editing_since: n.edited,
                        },
                    );
                    ui.add_space(60.0);
                };
                if readable {
                    centered(ui, render_preview);
                } else {
                    render_preview(ui);
                }
            });
        });
        if let Some(f) = &mut self.find {
            f.read_count = preview_out.find_count;
        }
        if preview_out.copied_code {
            self.info("Copied code");
        }
        self.loaded_image_uris.extend(preview_out.loaded_images);
        if let Some((uri, bytes, size)) = preview_out.zoom_mermaid {
            self.actions.push(Action::ZoomMermaid(uri, bytes, size));
        }
        if let Some((title, uri)) = preview_out.zoom_image {
            self.actions.push(Action::ZoomImage(title, uri));
        }
        if let Some(url) = preview_out.clicked {
            self.actions.push(Action::Link(url));
        }
        let max_y = (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
        (scroll_out.state.offset.y, max_y)
    }
}

/// Tallest an image is shown while editing; Read view shows it full size.
const PICTURE_MAX_HEIGHT: f32 = 420.0;
/// Space between an image line's text and its picture, and below the picture.
const PICTURE_GAP: f32 = 10.0;

/// An image shown under its `![](...)` line in the editor, or a YouTube link's video card.
struct Picture {
    /// The image; for a video, its thumbnail once downloaded.
    uri: Option<String>,
    size: egui::Vec2,
    video: bool,
}

impl Picture {
    /// Display size within `width`: never enlarged, at most `PICTURE_MAX_HEIGHT` tall.
    fn fit(&self, width: f32) -> egui::Vec2 {
        if self.video {
            return youtube::card_size(width);
        }
        if self.size.x <= 0.0 || self.size.y <= 0.0 {
            return egui::Vec2::ZERO;
        }
        let scale = (width / self.size.x).min(PICTURE_MAX_HEIGHT / self.size.y).min(1.0);
        self.size * scale
    }
}

/// Images on their own line in `text` whose size is known, and YouTube links, keyed by their
/// link. Other images (still loading, missing, on the web) get no preview; the loader
/// repaints when one is ready.
fn pictures(ctx: &egui::Context, root: &std::path::Path, note_rel: &str, text: &str) -> HashMap<String, Picture> {
    let mut out = HashMap::new();
    for url in image_lines(text).map(|(_, url)| url) {
        if out.contains_key(url) {
            continue;
        }
        if let Some(id) = youtube::video_id(url) {
            let uri = youtube::thumbnail(ctx, id);
            out.insert(url.to_string(), Picture { uri, size: egui::Vec2::ZERO, video: true });
            continue;
        }
        let Some(rel) = scrap_core::attachments::resolve(note_rel, url) else { continue };
        let path = root.join(rel);
        if !path.is_file() {
            continue;
        }
        let uri = crate::attach::file_uri(&path);
        let size = match ctx.try_load_texture(&uri, egui::TextureOptions::LINEAR, egui::SizeHint::default()) {
            Ok(egui::load::TexturePoll::Ready { texture }) => Some(texture.size),
            Ok(egui::load::TexturePoll::Pending { size }) => size,
            Err(_) => None,
        };
        if let Some(size) = size {
            out.insert(url.to_string(), Picture { uri: Some(uri), size, video: false });
        }
    }
    out
}

/// Image-only lines outside code blocks: (char index of the line's last character, link).
fn image_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut in_fence = false;
    let mut chars = 0;
    text.split_inclusive('\n').filter_map(move |line| {
        let start = chars;
        chars += line.chars().count();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            return None;
        }
        if in_fence {
            return None;
        }
        let url = markdown::preview_line(line)?;
        let body = line.trim_end_matches(['\n', '\r']);
        Some((start + body.chars().count().saturating_sub(1), url))
    })
}

/// Paints each picture in the room `markdown::highlight` left below its line.
fn paint_pictures(
    ui: &Ui,
    out: &egui::text_edit::TextEditOutput,
    text: &str,
    pictures: &HashMap<String, Picture>,
    size: f32,
    max_width: f32,
) {
    if pictures.is_empty() {
        return;
    }
    let width = max_width;
    for (last_char, url) in image_lines(text) {
        let Some(picture) = pictures.get(url) else { continue };
        let row = out.galley.pos_from_cursor(egui::text::CCursor::new(last_char));
        let top = out.galley_pos.y + row.top() + markdown::editor_row_height(size) + PICTURE_GAP / 2.0;
        let rect = egui::Rect::from_min_size(egui::pos2(out.galley_pos.x, top), picture.fit(width));
        if !ui.is_rect_visible(rect) {
            continue;
        }
        if picture.video {
            let hovered = ui.rect_contains_pointer(rect);
            youtube::paint(ui, rect, picture.uri.as_deref(), hovered);
        } else if let Some(uri) = &picture.uri {
            egui::Image::new(uri.as_str()).corner_radius(egui::CornerRadius::same(10)).paint_at(ui, rect);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompletionKind {
    Wiki,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CompletionTrigger {
    pub kind: CompletionKind,
    /// Char index right after `[[` or `#`.
    pub start_char: usize,
    pub query: String,
}

/// Detects an active `[[wikilink` or `#tag` token directly before `cursor_char`.
pub(crate) fn completion_trigger(text: &str, cursor_char: usize) -> Option<CompletionTrigger> {
    let chars: Vec<char> = text.chars().take(cursor_char).collect();
    if chars.is_empty() {
        return None;
    }
    let line_start = chars.iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1);
    let line = &chars[line_start..];

    // Check `[[query` (no closing `]]` or `|`/`#` yet).
    if let Some(pos) = line.windows(2).rposition(|w| w == ['[', '[']) {
        let after = &line[pos + 2..];
        if !after.iter().any(|&c| matches!(c, ']' | '|' | '\n')) {
            return Some(CompletionTrigger {
                kind: CompletionKind::Wiki,
                start_char: line_start + pos + 2,
                query: after.iter().collect(),
            });
        }
    }

    // Check `#tag` at word boundary (start of line or preceded by whitespace/`(`/`[`).
    let mut j = line.len();
    while j > 0 {
        let c = line[j - 1];
        if c.is_alphanumeric() || matches!(c, '_' | '-' | '/') {
            j -= 1;
        } else {
            break;
        }
    }
    if j > 0 && line[j - 1] == '#' {
        let preceded_ok = j == 1 || line[j - 2].is_whitespace() || matches!(line[j - 2], '(' | ',');
        if preceded_ok {
            let query: String = line[j..].iter().collect();
            return Some(CompletionTrigger {
                kind: CompletionKind::Tag,
                start_char: line_start + j,
                query,
            });
        }
    }
    None
}

fn completion_candidates(trigger: &CompletionTrigger, v: &scrap_core::vault::Vault) -> Vec<String> {
    let q = trigger.query.trim().to_lowercase();
    let score = |item: &str| {
        let low = item.to_lowercase();
        if q.is_empty() {
            Some(0)
        } else if low == q {
            None
        } else if low.starts_with(&q) {
            Some(100 - item.len() as i32)
        } else if low.contains(&q) {
            Some(50 - item.len() as i32)
        } else {
            None
        }
    };
    let mut scored: Vec<(i32, &str)> = Vec::new();
    if trigger.kind == CompletionKind::Wiki {
        for note in &v.notes {
            if let Some(s) = score(&note.name) {
                scored.push((s, note.name.as_str()));
            }
        }
    } else {
        for (tag, _) in v.all_tags_slice() {
            if let Some(s) = score(tag) {
                scored.push((s, tag.as_str()));
            }
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    scored.into_iter().take(8).map(|(_, s)| s.to_string()).collect()
}

fn apply_completion(text: &str, trigger: &CompletionTrigger, cursor_char: usize, choice: &str) -> (String, usize) {
    let start_byte = text.char_indices().nth(trigger.start_char).map_or(text.len(), |(b, _)| b);
    let end_byte = text.char_indices().nth(cursor_char).map_or(text.len(), |(b, _)| b);
    let tail = &text[end_byte..];
    let suffix = match trigger.kind {
        CompletionKind::Wiki if !tail.starts_with("]]") => "]]",
        CompletionKind::Wiki | CompletionKind::Tag => "",
    };
    let mut out = String::with_capacity(text.len() + choice.len() + suffix.len());
    out.push_str(&text[..start_byte]);
    out.push_str(choice);
    out.push_str(suffix);
    let new_cursor = out.chars().count();
    out.push_str(tail);
    (out, new_cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_wiki_and_tag_completions() {
        let s = "See [[dis";
        let t = completion_trigger(s, s.chars().count()).unwrap();
        assert_eq!(t.kind, CompletionKind::Wiki);
        assert_eq!(t.query, "dis");

        let s2 = "Done [[Note]] and #trans";
        let t2 = completion_trigger(s2, s2.chars().count()).unwrap();
        assert_eq!(t2.kind, CompletionKind::Tag);
        assert_eq!(t2.query, "trans");

        assert!(completion_trigger("https://example.com#sec", 23).is_none());
        let (applied, cur) = apply_completion("See [[dis", &t, 9, "Discovery");
        assert_eq!(applied, "See [[Discovery]]");
        assert_eq!(cur, applied.chars().count());
    }

    #[test]
    fn forget_editor_state_clears_stored_state() {
        let ctx = egui::Context::default();
        let rel = "notes/example.md";
        let id = editor_id(rel);
        let mut state = TextEditState::default();
        state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(3))));
        state.store(&ctx, id);
        assert!(TextEditState::load(&ctx, id).is_some());

        forget_editor_state(&ctx, rel);
        assert!(TextEditState::load(&ctx, id).is_none());
    }
}

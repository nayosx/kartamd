//! How the window is put together: sidebar, note header and toolbar, the main area,
//! and floating toasts.

use crate::app::{Action, App, Page, View};
use crate::editor::Op;
use crate::theme::{self, icon};
use crate::vault;
use crate::widgets::{self, Kind};
use eframe::egui::{
    self, Align, Align2, CentralPanel, Color32, CornerRadius, Frame, Layout, Margin, Panel, Popup, RichText, Stroke,
    Ui,
};

/// Width of the text column in the editor and reader.
pub const READABLE_WIDTH: f32 = 760.0;

impl App {
    pub(crate) fn layout(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        if self.vault.is_none() {
            CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| self.welcome_ui(ui));
            return;
        }

        let files_only = self.narrow && self.s.show_sidebar;
        if files_only {
            CentralPanel::default()
                .frame(Frame::new().fill(p.panel).inner_margin(Margin::same(12)))
                .show(ui, |ui| self.sidebar_ui(ui));
            return;
        }
        if self.s.show_sidebar {
            Panel::left("sidebar")
                .resizable(true)
                .default_size(268.0)
                .size_range(210.0..=440.0)
                .frame(Frame::new().fill(p.panel).inner_margin(Margin { left: 10, right: 10, top: 12, bottom: 10 }))
                .show(ui, |ui| self.sidebar_ui(ui));
        }

        match self.page {
            Page::Notes if self.note.is_some() => {
                let bg = self.note_background(ui.ctx());
                if self.s.show_tabs && !self.tabs.is_empty() {
                    Panel::top("tab-bar")
                        .frame(Frame::new().fill(p.panel).inner_margin(Margin { left: 6, right: 6, top: 4, bottom: 0 }))
                        .show_separator_line(true)
                        .show(ui, |ui| self.tab_bar(ui));
                }
                if self.s.show_links && !self.narrow {
                    Panel::right("links")
                        .resizable(true)
                        .default_size(250.0)
                        .size_range(200.0..=420.0)
                        .frame(Frame::new().fill(p.panel).inner_margin(Margin::same(14)))
                        .show(ui, |ui| self.links_ui(ui));
                }
                Panel::top("note-bar")
                    .frame(Frame::new().fill(bg).inner_margin(Margin { left: 12, right: 12, top: 8, bottom: 4 }))
                    .show_separator_line(false)
                    .show(ui, |ui| self.note_bar(ui));
                if self.s.view != View::Preview {
                    Panel::top("toolbar")
                        .frame(Frame::new().fill(bg).inner_margin(Margin { left: 12, right: 12, top: 2, bottom: 6 }))
                        .show_separator_line(true)
                        .show(ui, |ui| self.toolbar_ui(ui));
                }
                if self.find.is_some() {
                    Panel::top("find-bar")
                        .frame(Frame::new().fill(bg).inner_margin(Margin { left: 12, right: 12, top: 4, bottom: 6 }))
                        .show_separator_line(true)
                        .show(ui, |ui| self.find_bar(ui));
                }
                Panel::bottom("note-footer")
                    .frame(Frame::new().fill(bg).inner_margin(Margin::symmetric(16, 6)))
                    .show_separator_line(false)
                    .show(ui, |ui| self.note_footer(ui));
                CentralPanel::default().frame(Frame::new().fill(bg)).show(ui, |ui| self.note_body(ui));
            }
            Page::Notes => {
                if self.s.show_tabs && !self.tabs.is_empty() {
                    Panel::top("tab-bar")
                        .frame(Frame::new().fill(p.panel).inner_margin(Margin { left: 6, right: 6, top: 4, bottom: 0 }))
                        .show_separator_line(true)
                        .show(ui, |ui| self.tab_bar(ui));
                }
                CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| self.empty_ui(ui));
            }
            Page::Trash => {
                CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| self.trash_ui(ui));
            }
            Page::Settings => {
                CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| self.settings_ui(ui));
            }
        }
    }

    /// The open note's background: the page colour tinted with the note's colour, if it has one.
    fn note_background(&mut self, ctx: &egui::Context) -> Color32 {
        let p = theme::palette(ctx);
        let tint = self
            .note
            .as_mut()
            .and_then(|n| n.ensure_derived().color.as_deref().and_then(|c| p.text_color(c)));
        match tint {
            Some(c) => mix(p.bg, c, if ctx.theme() == egui::Theme::Dark { 0.13 } else { 0.16 }),
            None => p.bg,
        }
    }

    /// Sidebar toggle shown in page headers when the sidebar is hidden.
    pub(crate) fn sidebar_toggle(&mut self, ui: &mut Ui) {
        if !self.s.show_sidebar && widgets::icon_button(ui, icon::SIDEBAR_SIMPLE, "Show sidebar (Ctrl+\\)").clicked() {
            self.s.show_sidebar = true;
        }
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        let active_rel = self.note.as_ref().map(|n| n.rel.clone());
        let active_dirty = self.note.as_ref().is_some_and(|n| n.text != n.saved);
        let preview_rel = self.preview_tab.clone();
        let tabs = self.tabs.clone();
        let scroll_to_active = std::mem::take(&mut self.scroll_active_tab);
        let has_overflow = self.tab_scroll_max_x > 2.0;
        let mut actions = Vec::new();
        let new_folder = self.current_folder();

        let list_w = if tabs.len() >= 100 {
            58.0
        } else if tabs.len() >= 10 {
            50.0
        } else {
            42.0
        };
        let nav_w = if has_overflow { 56.0 } else { 0.0 };
        let right_reserve = list_w + 32.0 + nav_w;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if has_overflow {
                let can_left = self.tab_scroll_x > 1.0;
                if widgets::icon_button_ex(ui, icon::CARET_LEFT, "Scroll tabs left", false, can_left).clicked() {
                    self.tab_scroll_target_x = Some((self.tab_scroll_x - 200.0).max(0.0));
                }
            }

            let scroll_max_w = (ui.available_width() - (right_reserve - if has_overflow { 28.0 } else { 0.0 })).max(40.0);
            let mut out_rect = egui::Rect::NOTHING;
            let mut next_scroll_x = self.tab_scroll_x;
            let mut next_scroll_max = self.tab_scroll_max_x;

            ui.allocate_ui_with_layout(
                egui::vec2(scroll_max_w, 34.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let mut scroll = egui::ScrollArea::horizontal()
                        .id_salt("tab-bar-scroll")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
                    if let Some(tx) = self.tab_scroll_target_x.take() {
                        scroll = scroll.horizontal_scroll_offset(tx.max(0.0));
                    }
                    let out = scroll.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            for rel in &tabs {
                                let is_active = active_rel.as_deref() == Some(rel.as_str());
                                let is_preview = preview_rel.as_deref() == Some(rel.as_str());
                                let title = vault::stem(rel);
                                let (glyph, tint) = self
                                    .vault
                                    .as_ref()
                                    .and_then(|v| v.index_of(rel).map(|i| &v.notes[i]))
                                    .map_or((icon::FILE_TEXT, p.muted), |note| {
                                        let pinned = note.pinned();
                                        let g = if pinned { icon::PUSH_PIN } else { icon::FILE_TEXT };
                                        let c = note
                                            .color()
                                            .as_deref()
                                            .and_then(|cn| p.text_color(cn))
                                            .unwrap_or(if pinned { p.orange } else { p.blue });
                                        (g, c)
                                    });
                                let font = if is_active {
                                    egui::FontId::new(12.5, theme::semibold())
                                } else {
                                    egui::FontId::proportional(12.5)
                                };
                                let title_g = ui.painter().layout_no_wrap(title.clone(), font.clone(), p.text);
                                let dirty_w = if is_active && active_dirty { 12.0 } else { 0.0 };
                                let tab_w = (26.0 + title_g.size().x + dirty_w + 26.0).clamp(84.0, 220.0);
                                let (rect, _) = ui.allocate_exact_size(egui::vec2(tab_w, 28.0), egui::Sense::hover());

                                let close_rect = egui::Rect::from_center_size(
                                    egui::pos2(rect.right() - 13.0, rect.center().y),
                                    egui::vec2(18.0, 18.0),
                                );
                                let body_rect = egui::Rect::from_min_max(rect.min, egui::pos2(close_rect.left() - 2.0, rect.max.y));

                                let tip = if is_preview {
                                    format!("{rel}\nPreview tab — double-click to keep open")
                                } else {
                                    rel.clone()
                                };
                                let body_resp = ui
                                    .interact(body_rect, ui.id().with(("tab-body", rel)), egui::Sense::click())
                                    .on_hover_text(tip)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                let close_resp = ui
                                    .interact(close_rect, ui.id().with(("tab-close", rel)), egui::Sense::click())
                                    .on_hover_text("Close tab (Ctrl+W)")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);

                                let hovered = body_resp.hovered() || close_resp.hovered();
                                let radius = CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 };
                                if is_active {
                                    ui.painter().rect_filled(rect, radius, p.bg);
                                    ui.painter().rect_stroke(
                                        rect,
                                        radius,
                                        Stroke::new(1.0, p.border),
                                        egui::StrokeKind::Inside,
                                    );
                                } else if hovered {
                                    ui.painter().rect_filled(rect, radius, p.hover);
                                }

                                let cy = rect.center().y;
                                ui.painter().text(
                                    egui::pos2(rect.left() + 13.0, cy),
                                    Align2::CENTER_CENTER,
                                    glyph,
                                    egui::FontId::proportional(13.0),
                                    if is_active { tint } else { tint.gamma_multiply(0.75) },
                                );
                                let max_title_w = (close_rect.left() - (rect.left() + 25.0) - dirty_w).max(12.0);
                                let fg = if is_active { p.text } else { p.muted };
                                let g = widgets::line_ex(ui, &title, font, fg, max_title_w, is_preview);
                                let gx = rect.left() + 25.0;
                                ui.painter().galley(egui::pos2(gx, cy - g.size().y / 2.0), g.clone(), fg);
                                if is_active && active_dirty {
                                    ui.painter().text(
                                        egui::pos2(gx + g.size().x + 6.0, cy),
                                        Align2::CENTER_CENTER,
                                        "●",
                                        egui::FontId::proportional(8.0),
                                        p.faint,
                                    );
                                }

                                if is_active || hovered {
                                    if close_resp.hovered() {
                                        ui.painter().rect_filled(close_rect, CornerRadius::same(4), p.hover);
                                    }
                                    ui.painter().text(
                                        close_rect.center(),
                                        Align2::CENTER_CENTER,
                                        icon::X,
                                        egui::FontId::proportional(11.0),
                                        if close_resp.hovered() { p.text } else { p.faint },
                                    );
                                }

                                if scroll_to_active && is_active {
                                    body_resp.scroll_to_me(None);
                                }
                                if close_resp.clicked() || body_resp.middle_clicked() {
                                    actions.push(Action::CloseTab(rel.clone()));
                                } else if is_preview && body_resp.double_clicked() {
                                    actions.push(Action::KeepTab(rel.clone()));
                                } else if body_resp.clicked() && !is_active {
                                    actions.push(Action::Open(rel.clone()));
                                }
                                let rel_menu = rel.clone();
                                body_resp.context_menu(|ui| {
                                    ui.set_min_width(180.0);
                                    if is_preview {
                                        if widgets::menu_item(ui, icon::PUSH_PIN, "Keep open").clicked() {
                                            actions.push(Action::KeepTab(rel_menu.clone()));
                                            ui.close();
                                        }
                                        ui.separator();
                                    }
                                    if widgets::menu_item(ui, icon::X, "Close").clicked() {
                                        actions.push(Action::CloseTab(rel_menu.clone()));
                                        ui.close();
                                    }
                                    if widgets::menu_item(ui, icon::X, "Close others").clicked() {
                                        actions.push(Action::CloseOtherTabs(rel_menu.clone()));
                                        ui.close();
                                    }
                                    if widgets::menu_item(ui, icon::X, "Close all").clicked() {
                                        actions.push(Action::CloseAllTabs);
                                        ui.close();
                                    }
                                });
                            }
                        });
                    });
                    out_rect = out.inner_rect;
                    next_scroll_x = out.state.offset.x;
                    next_scroll_max = (out.content_size.x - out.inner_rect.width()).max(0.0);
                },
            );

            self.tab_scroll_x = next_scroll_x;
            self.tab_scroll_max_x = next_scroll_max;

            // Convert vertical mouse wheel scrolling over the tab bar into horizontal scroll.
            let pointer_over_tabs = ui.ctx().input(|i| i.pointer.hover_pos().is_some_and(|pos| out_rect.contains(pos)));
            if pointer_over_tabs && self.tab_scroll_max_x > 1.0 {
                let (dx, dy) = ui.ctx().input(|i| {
                    i.events.iter().fold((0.0f32, 0.0f32), |(ax, ay), ev| {
                        if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                            let mult = match unit {
                                egui::MouseWheelUnit::Point => 1.0,
                                egui::MouseWheelUnit::Line => 24.0,
                                egui::MouseWheelUnit::Page => 200.0,
                            };
                            (ax + delta.x * mult, ay + delta.y * mult)
                        } else {
                            (ax, ay)
                        }
                    })
                });
                if dy.abs() > 0.0 && dx.abs() < dy.abs() {
                    self.tab_scroll_target_x = Some((self.tab_scroll_x - dy).clamp(0.0, self.tab_scroll_max_x));
                    ui.ctx().request_repaint();
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if widgets::icon_button(ui, icon::PLUS, "New note (Ctrl+N)").clicked() {
                    actions.push(Action::NewNote(new_folder));
                }

                let list_label = format!("{} {}", tabs.len(), icon::CARET_DOWN);
                let (list_rect, list_btn) = ui.allocate_exact_size(egui::vec2(list_w, 26.0), egui::Sense::click());
                if list_btn.hovered() {
                    ui.painter().rect_filled(list_rect, CornerRadius::same(6), p.hover);
                }
                ui.painter().text(
                    list_rect.center(),
                    Align2::CENTER_CENTER,
                    list_label,
                    egui::FontId::new(12.0, theme::semibold()),
                    if list_btn.hovered() { p.text } else { p.muted },
                );
                let list_btn = list_btn
                    .on_hover_text("Open tabs (Ctrl+Shift+O)")
                    .on_hover_cursor(egui::CursorIcon::PointingHand);

                Popup::menu(&list_btn)
                    .width(270.0)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            for rel in &tabs {
                                let is_active = active_rel.as_deref() == Some(rel.as_str());
                                let title = vault::stem(rel);
                                let folder = vault::parent(rel);
                                let (glyph, tint) = if is_active {
                                    (icon::CHECK, p.accent)
                                } else {
                                    self.vault
                                        .as_ref()
                                        .and_then(|v| v.index_of(rel).map(|i| &v.notes[i]))
                                        .map_or((icon::FILE_TEXT, p.muted), |note| {
                                            let pinned = note.pinned();
                                            let g = if pinned { icon::PUSH_PIN } else { icon::FILE_TEXT };
                                            let c = note
                                                .color()
                                                .as_deref()
                                                .and_then(|cn| p.text_color(cn))
                                                .unwrap_or(if pinned { p.orange } else { p.blue });
                                            (g, c)
                                        })
                                };

                                let (row_rect, _) =
                                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::hover());
                                let close_rect = egui::Rect::from_center_size(
                                    egui::pos2(row_rect.right() - 14.0, row_rect.center().y),
                                    egui::vec2(20.0, 20.0),
                                );
                                let body_rect = egui::Rect::from_min_max(
                                    row_rect.min,
                                    egui::pos2(close_rect.left() - 2.0, row_rect.max.y),
                                );
                                let body_resp = ui
                                    .interact(body_rect, ui.id().with(("tab-dd-body", rel)), egui::Sense::click())
                                    .on_hover_text(rel)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                let close_resp = ui
                                    .interact(close_rect, ui.id().with(("tab-dd-close", rel)), egui::Sense::click())
                                    .on_hover_text("Close tab")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);

                                if is_active {
                                    ui.painter().rect_filled(row_rect, CornerRadius::same(6), p.accent_soft);
                                } else if body_resp.hovered() || close_resp.hovered() {
                                    ui.painter().rect_filled(row_rect, CornerRadius::same(6), p.hover);
                                }

                                let cy = row_rect.center().y;
                                ui.painter().text(
                                    egui::pos2(row_rect.left() + 14.0, cy),
                                    Align2::CENTER_CENTER,
                                    glyph,
                                    egui::FontId::proportional(13.0),
                                    tint,
                                );
                                let text_left = row_rect.left() + 28.0;
                                let max_w = (close_rect.left() - text_left - 4.0).max(20.0);
                                let font = if is_active {
                                    egui::FontId::new(12.5, theme::semibold())
                                } else {
                                    egui::FontId::proportional(12.5)
                                };
                                let is_preview = preview_rel.as_deref() == Some(rel.as_str());
                                let title_g = widgets::line_ex(ui, &title, font, p.text, max_w, is_preview);
                                let tw = title_g.size().x;
                                ui.painter().galley(egui::pos2(text_left, cy - title_g.size().y / 2.0), title_g, p.text);
                                if !folder.is_empty() && tw + 18.0 < max_w {
                                    let f_max = max_w - tw - 8.0;
                                    let fg = widgets::line(ui, folder, egui::FontId::proportional(11.0), p.faint, f_max);
                                    ui.painter().galley(
                                        egui::pos2(text_left + tw + 8.0, cy - fg.size().y / 2.0),
                                        fg,
                                        p.faint,
                                    );
                                }

                                if close_resp.hovered() {
                                    ui.painter().rect_filled(close_rect, CornerRadius::same(4), p.surface);
                                }
                                ui.painter().text(
                                    close_rect.center(),
                                    Align2::CENTER_CENTER,
                                    icon::X,
                                    egui::FontId::proportional(11.0),
                                    if close_resp.hovered() { p.text } else { p.faint },
                                );

                                if close_resp.clicked() {
                                    actions.push(Action::CloseTab(rel.clone()));
                                } else if body_resp.clicked() {
                                    actions.push(Action::Open(rel.clone()));
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        if let Some(cur) = &active_rel {
                            if widgets::menu_item(ui, icon::X, "Close others").clicked() {
                                actions.push(Action::CloseOtherTabs(cur.clone()));
                                ui.close();
                            }
                        }
                        if widgets::menu_item(ui, icon::X, "Close all").clicked() {
                            actions.push(Action::CloseAllTabs);
                            ui.close();
                        }
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Ctrl+Tab switcher · Cmd+1–9 jump")
                                    .size(11.0)
                                    .color(p.faint),
                            );
                        });
                    });

                if has_overflow {
                    let can_right = self.tab_scroll_x + 1.0 < self.tab_scroll_max_x;
                    if widgets::icon_button_ex(ui, icon::CARET_RIGHT, "Scroll tabs right", false, can_right).clicked() {
                        self.tab_scroll_target_x = Some((self.tab_scroll_x + 200.0).min(self.tab_scroll_max_x));
                    }
                }
            });
        });
        self.actions.extend(actions);
    }

    pub(crate) fn tab_switcher_ui(&mut self, ctx: &egui::Context) {
        let Some(sw) = &mut self.tab_switcher else { return };
        if sw.items.is_empty() {
            self.tab_switcher = None;
            return;
        }
        let p = theme::palette(ctx);
        let active_rel = self.note.as_ref().map(|n| n.rel.clone());
        let preview_rel = self.preview_tab.clone();
        let len = sw.items.len();

        let hit_key = |m: egui::Modifiers, k: egui::Key| ctx.input_mut(|i| i.consume_key(m, k));
        let prev = hit_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Tab)
            || hit_key(egui::Modifiers::SHIFT, egui::Key::Tab)
            || hit_key(egui::Modifiers::CTRL, egui::Key::ArrowUp)
            || hit_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
        let next = !prev
            && (hit_key(egui::Modifiers::CTRL, egui::Key::Tab)
                || hit_key(egui::Modifiers::NONE, egui::Key::Tab)
                || hit_key(egui::Modifiers::CTRL, egui::Key::ArrowDown)
                || hit_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
        if prev {
            sw.selected = (sw.selected + len - 1) % len;
        } else if next {
            sw.selected = (sw.selected + 1) % len;
        }
        sw.selected = sw.selected.min(len - 1);

        let enter = hit_key(egui::Modifiers::NONE, egui::Key::Enter)
            || hit_key(egui::Modifiers::CTRL, egui::Key::Enter);
        let ctrl_released = sw.hold_ctrl && ctx.input(|i| !i.modifiers.ctrl);

        let mut picked: Option<usize> = None;
        let id = egui::Id::new("tab-switcher");
        let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, [0.0, 96.0]);
        let width = (ctx.content_rect().width() - 32.0).min(500.0);
        let modal = egui::Modal::new(id)
            .area(area)
            .backdrop_color(Color32::from_black_alpha(if ctx.theme() == egui::Theme::Dark { 110 } else { 55 }))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(ctx.style_of(ctx.theme()).visuals.window_shadow)
                    .inner_margin(Margin::same(8)),
            )
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(RichText::new(icon::COLUMNS).size(15.0).color(p.muted));
                    ui.label(RichText::new("Open tabs").family(theme::semibold()).size(14.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(8.0);
                        ui.label(RichText::new(format!("{len}")).size(12.0).color(p.faint));
                    });
                });
                ui.add_space(6.0);
                let r = ui.available_rect_before_wrap();
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.border));
                ui.add_space(6.0);

                egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (k, rel) in sw.items.iter().enumerate() {
                        let is_selected = k == sw.selected;
                        let is_active = active_rel.as_deref() == Some(rel.as_str());
                        let is_preview = preview_rel.as_deref() == Some(rel.as_str());
                        let title = vault::stem(rel);
                        let folder = vault::parent(rel);
                        let (glyph, tint) = self
                            .vault
                            .as_ref()
                            .and_then(|v| v.index_of(rel).map(|i| &v.notes[i]))
                            .map_or((icon::FILE_TEXT, p.muted), |note| {
                                let pinned = note.pinned();
                                let g = if pinned { icon::PUSH_PIN } else { icon::FILE_TEXT };
                                let c = note
                                    .color()
                                    .as_deref()
                                    .and_then(|cn| p.text_color(cn))
                                    .unwrap_or(if pinned { p.orange } else { p.blue });
                                (g, c)
                            });

                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), egui::Sense::click());
                        if is_selected {
                            ui.painter().rect_filled(rect, CornerRadius::same(8), p.accent_soft);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::same(8), p.hover);
                        }
                        let cy = rect.center().y;
                        ui.painter().text(
                            egui::pos2(rect.left() + 18.0, cy),
                            Align2::CENTER_CENTER,
                            glyph,
                            egui::FontId::proportional(15.0),
                            tint,
                        );
                        let right_pad = if is_active { 62.0 } else { 14.0 };
                        let text_left = rect.left() + 34.0;
                        let avail_w = (rect.right() - text_left - right_pad).max(30.0);
                        let title_g = widgets::line_ex(
                            ui,
                            &title,
                            egui::FontId::new(13.5, theme::semibold()),
                            p.text,
                            avail_w,
                            is_preview,
                        );
                        let tw = title_g.size().x;
                        ui.painter().galley(egui::pos2(text_left, cy - title_g.size().y / 2.0), title_g, p.text);
                        if !folder.is_empty() && tw + 20.0 < avail_w {
                            let fg = widgets::line(
                                ui,
                                folder,
                                egui::FontId::proportional(12.0),
                                p.muted,
                                avail_w - tw - 10.0,
                            );
                            ui.painter().galley(
                                egui::pos2(text_left + tw + 10.0, cy - fg.size().y / 2.0),
                                fg,
                                p.muted,
                            );
                        }
                        if is_active {
                            ui.painter().text(
                                egui::pos2(rect.right() - 12.0, cy),
                                Align2::RIGHT_CENTER,
                                "current",
                                egui::FontId::proportional(11.5),
                                p.faint,
                            );
                        }

                        if is_selected && (prev || next) {
                            resp.scroll_to_me(None);
                        }
                        if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                            sw.selected = k;
                        }
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            picked = Some(k);
                        }
                    }
                });

                ui.add_space(4.0);
                let r = ui.available_rect_before_wrap();
                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, p.border));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    let hint = if sw.hold_ctrl {
                        "Tab / ↑↓ to move  ·  Release Ctrl or Enter to open  ·  Esc to cancel"
                    } else {
                        "↑↓ / Tab to move  ·  Enter to open  ·  Esc to cancel"
                    };
                    ui.label(RichText::new(hint).size(11.0).color(p.faint));
                });
            });

        if enter || ctrl_released {
            picked = Some(sw.selected);
        }
        let target = picked.and_then(|k| sw.items.get(k).cloned());
        if modal.should_close() || picked.is_some() {
            self.tab_switcher = None;
            self.focus_editor = true;
            if let Some(rel) = target {
                if active_rel.as_deref() != Some(rel.as_str()) {
                    self.actions.push(Action::Open(rel));
                }
            }
        }
    }

    fn note_bar(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        let Some(n) = &mut self.note else { return };
        let rel = n.rel.clone();
        let dirty = n.text != n.saved;
        let d = n.ensure_derived();
        let pinned = d.pinned;
        let color = d.color.clone();
        let tags = d.tags.clone();
        let props = d.props.clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            self.sidebar_toggle(ui);
            if widgets::icon_button_ex(ui, icon::ARROW_LEFT, "Back (Ctrl+Alt+←)", false, self.hist_pos > 0).clicked() {
                self.actions.push(Action::Back);
            }
            let fwd = self.hist_pos + 1 < self.history.len();
            if widgets::icon_button_ex(ui, icon::ARROW_RIGHT, "Forward (Ctrl+Alt+→)", false, fwd).clicked() {
                self.actions.push(Action::Forward);
            }
            ui.add_space(8.0);

            // Breadcrumb: folders, then the note's name.
            let folder = vault::parent(&rel);
            if !folder.is_empty() {
                for part in folder.split('/') {
                    ui.label(RichText::new(part).color(p.muted));
                    ui.label(RichText::new(" / ").color(p.faint));
                }
            }
            ui.label(RichText::new(vault::stem(&rel)).family(theme::semibold()).size(14.5));
            if dirty {
                ui.add_space(6.0);
                ui.label(RichText::new("●").size(9.0).color(p.faint)).on_hover_text("Unsaved changes");
            }
            if pinned {
                ui.add_space(6.0);
                ui.label(RichText::new(icon::PUSH_PIN).size(13.0).color(p.orange)).on_hover_text("Pinned");
            }
            ui.add_space(8.0);
            if !tags.is_empty() || !props.is_empty() {
                let count = if !tags.is_empty() { tags.len() } else { props.len() };
                let label = format!("{}  {count}", icon::TAG);
                let tip = if !tags.is_empty() {
                    tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join("  ")
                } else {
                    props.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n")
                };
                let btn = ui
                    .add(
                        egui::Button::new(RichText::new(label).size(12.0).color(p.aqua))
                            .fill(p.hover)
                            .corner_radius(CornerRadius::same(10))
                            .min_size(egui::vec2(0.0, 22.0)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tip);
                Popup::menu(&btn)
                    .width(280.0)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        ui.set_width(268.0);
                        let mut actions = Vec::new();
                        if !tags.is_empty() {
                            ui.label(RichText::new("TAGS").size(11.0).color(p.faint));
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                                for tag in &tags {
                                    let chip = egui::Button::new(RichText::new(format!("#{tag}")).size(12.0).color(p.aqua))
                                        .fill(p.hover)
                                        .corner_radius(CornerRadius::same(10))
                                        .min_size(egui::vec2(0.0, 22.0));
                                    if ui
                                        .add(chip)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text("Find notes with this tag")
                                        .clicked()
                                    {
                                        actions.push(Action::SearchFor(format!("#{tag}")));
                                        ui.close();
                                    }
                                }
                            });
                        }
                        if !props.is_empty() {
                            if !tags.is_empty() {
                                ui.add_space(6.0);
                                ui.separator();
                                ui.add_space(4.0);
                            }
                            ui.label(RichText::new("PROPERTIES").size(11.0).color(p.faint));
                            ui.add_space(4.0);
                            for (k, v) in &props {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(RichText::new(format!("{k}:")).size(12.0).color(p.muted));
                                    ui.add(egui::Label::new(RichText::new(v).size(12.5).color(p.text)).wrap());
                                });
                            }
                        }
                        ui.add_space(4.0);
                        ui.separator();
                        if widgets::menu_item(ui, icon::TAG, "Edit tags…").clicked() {
                            actions.push(Action::EditTags(rel.clone()));
                            ui.close();
                        }
                        self.actions.extend(actions);
                    });
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let more = widgets::icon_button(ui, icon::DOTS_THREE, "More");
                Popup::menu(&more).show(|ui| {
                    let mut actions = Vec::new();
                    note_menu(ui, &rel, pinned, color.as_deref(), true, self.s.word_wrap, &self.s.menus.note_header, &mut actions);
                    self.actions.extend(actions);
                });
                let links = widgets::icon_button_ex(ui, icon::LINK_SIMPLE, "Links and outline", self.s.show_links, true);
                if links.clicked() {
                    self.s.show_links = !self.s.show_links;
                }
                let find_open = self.find.is_some();
                let find_btn = widgets::icon_button_ex(ui, icon::MAGNIFYING_GLASS, "Find in note (Ctrl+F)", find_open, true);
                if find_btn.clicked() {
                    if find_open {
                        self.find = None;
                        self.focus_editor = true;
                    } else {
                        self.actions.push(Action::Find);
                    }
                }
                ui.add_space(6.0);
                let mut view = self.s.view;
                let mut options = vec![
                    (View::Edit, icon::PENCIL_SIMPLE, "Edit"),
                    (View::Preview, icon::BOOK_OPEN, "Read"),
                ];
                if !self.narrow {
                    options.push((View::Split, icon::COLUMNS, ""));
                }
                if widgets::segmented(ui, &mut view, &options) {
                    self.actions.push(Action::SetView(view));
                }
            });
        });
    }

    fn toolbar_ui(&mut self, ui: &mut Ui) {
        let (can_undo, can_redo) = self.undo_state();
        centered(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                let mut tool = |ui: &mut Ui, glyph: &str, tip: &str, op: Op, enabled: bool| {
                    if widgets::icon_button_ex(ui, glyph, tip, false, enabled).clicked() {
                        self.actions.push(Action::Format(op));
                    }
                };
                tool(ui, icon::ARROW_U_UP_LEFT, "Undo (Ctrl+Z)", Op::Undo, can_undo);
                tool(ui, icon::ARROW_U_UP_RIGHT, "Redo (Ctrl+Y)", Op::Redo, can_redo);
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                tool(ui, icon::TEXT_H, "Heading", Op::Heading, true);
                tool(ui, icon::TEXT_B, "Bold (Ctrl+B)", Op::Bold, true);
                tool(ui, icon::TEXT_ITALIC, "Italic (Ctrl+I)", Op::Italic, true);
                tool(ui, icon::TEXT_STRIKETHROUGH, "Strikethrough", Op::Strike, true);
                tool(ui, icon::LIST_BULLETS, "Bulleted list", Op::List, true);
                tool(ui, icon::CHECK_SQUARE, "Checklist", Op::Checklist, true);
                tool(ui, icon::QUOTES, "Quote", Op::Quote, true);
                tool(ui, icon::BRACKETS_SQUARE, "Link to a note ([[ ]])", Op::WikiLink, true);
                tool(ui, icon::CODE, "Code", Op::Code, true);
                let colors = widgets::icon_button(ui, icon::PALETTE, "Text colour");
                Popup::menu(&colors).show(|ui| {
                    if let Some(op) = color_menu(ui) {
                        self.actions.push(Action::Format(op));
                        ui.close();
                    }
                });
                let more = widgets::icon_button(ui, icon::TEXT_AA, "More formatting: headings, tables, links…");
                Popup::menu(&more).show(|ui| {
                    if let Some(op) = formatting_menu(ui) {
                        self.actions.push(Action::Format(op));
                        ui.close();
                    }
                });
                if widgets::icon_button(ui, icon::IMAGE, "Add images… (or drop them on the window)").clicked() {
                    self.actions.push(Action::AddImages(None));
                }
                if widgets::icon_button(ui, icon::PAPERCLIP, "Attach files… (or drop them on the window)").clicked() {
                    self.actions.push(Action::AttachFiles(None));
                }
            });
        });
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        let Some(n) = &self.note else { return };
        let is_preview = self.s.view == View::Preview;
        let Some(f) = &mut self.find else { return };
        let total = if is_preview {
            f.read_count
        } else {
            f.matches(&n.rel, n.rev, &n.text).len()
        };
        if total > 0 {
            f.current %= total;
        } else {
            f.current = 0;
        }

        let mut close = false;
        let mut prev = false;
        let mut next = false;
        let mut replace_one = false;
        let mut replace_all = false;
        let mut switch_to_edit = false;
        let modal_open = self.search.is_some() || self.dialog.is_some();

        centered(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(icon::MAGNIFYING_GLASS).size(15.0).color(p.muted));
                let frame = Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(8, 5));
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut f.query)
                        .hint_text(RichText::new("Find in note").color(p.faint))
                        .frame(frame)
                        .desired_width(240.0),
                );
                if f.focus {
                    edit.request_focus();
                    f.focus = false;
                }
                if edit.changed() {
                    f.current = 0;
                    f.jump = true;
                }
                if !modal_open {
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close = true;
                    }
                    if edit.has_focus() {
                        if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter)) {
                            prev = true;
                            edit.request_focus();
                        } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                            next = true;
                            edit.request_focus();
                        }
                    }
                }
                if !f.query.is_empty() {
                    let (text, color) = if total == 0 {
                        ("No matches".to_string(), p.danger)
                    } else {
                        (format!("{} / {}", f.current + 1, total), p.muted)
                    };
                    ui.label(RichText::new(text).size(12.0).color(color));
                }
                if widgets::icon_button_ex(ui, icon::CARET_UP, "Previous match (Shift+Enter)", false, total > 0).clicked() {
                    prev = true;
                }
                if widgets::icon_button_ex(ui, icon::CARET_DOWN, "Next match (Enter)", false, total > 0).clicked() {
                    next = true;
                }
                if widgets::icon_button_ex(ui, icon::SWAP, "Replace (Ctrl+H)", f.replace_open, true).clicked() {
                    f.replace_open = !f.replace_open;
                    if f.replace_open {
                        f.focus_replace = true;
                        if is_preview {
                            switch_to_edit = true;
                        }
                    }
                }
                if widgets::icon_button(ui, icon::X, "Close (Esc)").clicked() {
                    close = true;
                }
            });
            if f.replace_open && !is_preview {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(icon::SWAP).size(15.0).color(p.muted));
                    let frame = Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(8, 5));
                    let rep_edit = ui.add(
                        egui::TextEdit::singleline(&mut f.replace)
                            .hint_text(RichText::new("Replace with").color(p.faint))
                            .frame(frame)
                            .desired_width(240.0),
                    );
                    if f.focus_replace {
                        rep_edit.request_focus();
                        f.focus_replace = false;
                    }
                    if !modal_open && rep_edit.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                        if total > 0 {
                            replace_one = true;
                        }
                        rep_edit.request_focus();
                    }
                    if widgets::button_ex(ui, Kind::Secondary, "", "Replace", total > 0).clicked() {
                        replace_one = true;
                    }
                    if widgets::button_ex(ui, Kind::Secondary, "", "All", total > 0).clicked() {
                        replace_all = true;
                    }
                });
            }
        });

        if total > 0 {
            if prev {
                f.current = if f.current == 0 { total - 1 } else { f.current - 1 };
                f.jump = true;
            } else if next {
                f.current = (f.current + 1) % total;
                f.jump = true;
            }
        }
        if switch_to_edit {
            self.s.view = View::Edit;
        }
        if replace_one {
            self.actions.push(Action::ReplaceOne);
        } else if replace_all {
            self.actions.push(Action::ReplaceAll);
        }
        if close {
            self.find = None;
            self.focus_editor = true;
        }
    }

    fn note_footer(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        let Some(n) = &mut self.note else { return };
        let rel = n.rel.clone();
        let is_dirty = n.text != n.saved;
        let save_err = n.save_error.clone();
        let d = n.ensure_derived();
        let words = d.words;
        let chars = d.chars;
        let edited = self
            .vault
            .as_ref()
            .and_then(|v| v.index_of(&rel).map(|i| v.notes[i].modified))
            .map(crate::time::ago)
            .unwrap_or_default();
        let mut parts = Vec::new();
        if save_err.is_none() {
            if is_dirty {
                parts.push("Saving…".to_string());
            } else if !edited.is_empty() {
                parts.push(format!("Edited {edited}"));
            }
        }
        parts.push(format!("{} word{}", thousands(words), if words == 1 { "" } else { "s" }));
        parts.push(format!("{} character{}", thousands(chars), if chars == 1 { "" } else { "s" }));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(parts.join("  ·  ")).size(11.5).color(p.faint));
            if let Some(err) = save_err {
                ui.add_space(10.0);
                let resp = ui
                    .add(
                        egui::Label::new(
                            RichText::new(format!("{} Save failed", icon::WARNING_CIRCLE))
                                .size(11.5)
                                .color(p.danger),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .on_hover_text(format!("{err}\nClick to retry"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    self.actions.push(Action::Save);
                }
            }
        });
    }

    pub(crate) fn toasts_ui(&mut self, ctx: &egui::Context) {
        if self.toasts.is_empty() {
            return;
        }
        let p = theme::palette(ctx);
        let mut dismiss = None;
        let mut run = None;
        egui::Area::new("toasts".into())
            .anchor(Align2::RIGHT_BOTTOM, [-18.0, -18.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                for (i, t) in self.toasts.iter().enumerate() {
                    Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(10))
                        .shadow(ui.visuals().popup_shadow)
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_max_width(420.0);
                            ui.horizontal(|ui| {
                                let (glyph, color) =
                                    if t.err { (icon::WARNING_CIRCLE, p.danger) } else { (icon::CHECK_CIRCLE, p.success) };
                                ui.label(RichText::new(glyph).size(17.0).color(color));
                                let first = t.text.lines().next().unwrap_or("");
                                let label = ui.add(egui::Label::new(first).wrap());
                                if t.text.lines().count() > 1 {
                                    label.on_hover_text(&t.text);
                                }
                                if let Some((name, action)) = &t.action {
                                    if widgets::button(ui, Kind::Ghost, "", name).clicked() {
                                        run = Some(action.clone());
                                        dismiss = Some(i);
                                    }
                                }
                                if t.err && widgets::icon_button(ui, icon::X, "Dismiss").clicked() {
                                    dismiss = Some(i);
                                }
                            });
                        });
                    ui.add_space(8.0);
                }
            });
        if let Some(i) = dismiss {
            self.toasts.remove(i);
        }
        if let Some(a) = run {
            self.actions.push(a);
        }
    }

    pub(crate) fn image_zoom_ui(&mut self, ctx: &egui::Context) {
        let Some(z) = &mut self.image_zoom else { return };
        let p = theme::palette(ctx);
        let bounds = ctx.content_rect();
        let size = egui::vec2((bounds.width() * 0.92).max(400.0), (bounds.height() * 0.90).max(320.0));
        let mut close = false;

        let (uri, is_svg) = match &z.source {
            crate::app::ZoomSource::Bytes { uri, bytes } => {
                crate::mermaid::pin_zoom_uri(ctx, Some(uri));
                if !z.bytes_registered {
                    ctx.include_bytes(uri.clone(), bytes.clone());
                    z.bytes_registered = true;
                }
                (uri.clone(), true)
            }
            crate::app::ZoomSource::Uri(uri) => {
                crate::mermaid::pin_zoom_uri(ctx, None);
                (uri.clone(), false)
            }
        };
        if z.natural_size.is_none() {
            if let Ok(egui::load::TexturePoll::Ready { texture }) =
                ctx.try_load_texture(&uri, egui::TextureOptions::LINEAR, egui::load::SizeHint::Scale(1.0.into()))
            {
                let nat = texture.size;
                z.natural_size = Some(nat);
                if is_svg {
                    let max_dim = nat.x.max(nat.y).max(1.0);
                    let target = (2.5 * ctx.pixels_per_point()).max(1.0);
                    let rs = target.min(3072.0 / max_dim).max(1.0);
                    z.raster_scale = Some(rs);
                }
            }
        }

        let modal = egui::Modal::new(egui::Id::new("image-zoom"))
            .backdrop_color(Color32::from_black_alpha(if ctx.theme() == egui::Theme::Dark { 155 } else { 95 }))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(ctx.style_of(ctx.theme()).visuals.window_shadow)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.set_width(size.x - 28.0);
                ui.set_height(size.y - 28.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&z.title).family(theme::semibold()).size(15.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if widgets::icon_button(ui, icon::X, "Close (Esc)").clicked() {
                            close = true;
                        }
                        if widgets::button(ui, Kind::Secondary, "", "Fit").on_hover_text("Fit to view (1)").clicked() {
                            z.fit_next = true;
                        }
                        if widgets::button(ui, Kind::Secondary, "", "100%").on_hover_text("Actual size (0)").clicked() {
                            z.scale = 1.0;
                            z.pan = egui::Vec2::ZERO;
                        }
                        if widgets::icon_button(ui, icon::PLUS, "Zoom in (+)").clicked() {
                            let (s, pan) = zoom_around(z.pan, z.scale, 1.25, None);
                            z.scale = s;
                            z.pan = pan;
                        }
                        ui.label(RichText::new(format!("{}%", (z.scale * 100.0).round() as i32)).size(12.5).color(p.muted));
                        if widgets::icon_button(ui, icon::MINUS, "Zoom out (−)").clicked() {
                            let (s, pan) = zoom_around(z.pan, z.scale, 1.0 / 1.25, None);
                            z.scale = s;
                            z.pan = pan;
                        }
                    });
                });
                ui.separator();

                let footer_h = 20.0;
                let canvas_h = (ui.available_height() - footer_h - 6.0).max(120.0);
                let canvas_w = ui.available_width().max(120.0);
                let (canvas, resp) = ui.allocate_exact_size(egui::vec2(canvas_w, canvas_h), egui::Sense::click_and_drag());
                ui.painter().rect_filled(canvas, CornerRadius::same(8), p.code_bg);
                ui.painter().rect_stroke(canvas, CornerRadius::same(8), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);

                if z.fit_next {
                    if let Some(nat) = z.natural_size {
                        z.scale = fit_scale(canvas.size(), nat);
                        z.pan = egui::Vec2::ZERO;
                        z.fit_next = false;
                    }
                }

                // Drag to pan (left or middle mouse button).
                if resp.dragged() || resp.dragged_by(egui::PointerButton::Middle) {
                    z.pan += resp.drag_delta();
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }

                // Double-click toggles between Fit and 100%.
                if resp.double_clicked() {
                    if (z.scale - 1.0).abs() < 0.08 {
                        z.fit_next = true;
                    } else {
                        z.scale = 1.0;
                        z.pan = egui::Vec2::ZERO;
                    }
                }

                // Trackpad pinch / Ctrl+scroll zooms around cursor; 2-finger scroll pans.
                if resp.hovered() || resp.dragged() {
                    let zd = ui.input(|i| i.zoom_delta());
                    if (zd - 1.0).abs() > 0.001 {
                        let anchor = ui.input(|i| i.pointer.hover_pos()).map(|pos| pos - canvas.center());
                        let (s, pan) = zoom_around(z.pan, z.scale, zd, anchor);
                        z.scale = s;
                        z.pan = pan;
                    } else {
                        let scroll = ui.input(|i| {
                            let mut d = egui::Vec2::ZERO;
                            for ev in &i.events {
                                if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                                    d += match unit {
                                        egui::MouseWheelUnit::Point => *delta,
                                        egui::MouseWheelUnit::Line => *delta * 24.0,
                                        egui::MouseWheelUnit::Page => *delta * 240.0,
                                    };
                                }
                            }
                            d
                        });
                        if scroll != egui::Vec2::ZERO {
                            z.pan += scroll;
                        }
                    }
                }

                // Keyboard shortcuts (Figma-like).
                let shift = ui.input(|i| i.modifiers.shift);
                let step = if shift { 180.0 } else { 60.0 };
                let hit = |m: egui::Modifiers, k: egui::Key| ui.input_mut(|i| i.consume_key(m, k));
                if hit(egui::Modifiers::NONE, egui::Key::Plus)
                    || hit(egui::Modifiers::SHIFT, egui::Key::Plus)
                    || hit(egui::Modifiers::COMMAND, egui::Key::Plus)
                    || hit(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Plus)
                    || hit(egui::Modifiers::NONE, egui::Key::Equals)
                    || hit(egui::Modifiers::SHIFT, egui::Key::Equals)
                    || hit(egui::Modifiers::COMMAND, egui::Key::Equals)
                    || hit(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Equals)
                {
                    let (s, pan) = zoom_around(z.pan, z.scale, 1.25, None);
                    z.scale = s;
                    z.pan = pan;
                } else if hit(egui::Modifiers::NONE, egui::Key::Minus)
                    || hit(egui::Modifiers::SHIFT, egui::Key::Minus)
                    || hit(egui::Modifiers::COMMAND, egui::Key::Minus)
                {
                    let (s, pan) = zoom_around(z.pan, z.scale, 1.0 / 1.25, None);
                    z.scale = s;
                    z.pan = pan;
                } else if hit(egui::Modifiers::NONE, egui::Key::Num0)
                    || hit(egui::Modifiers::SHIFT, egui::Key::Num0)
                    || hit(egui::Modifiers::COMMAND, egui::Key::Num0)
                {
                    z.scale = 1.0;
                    z.pan = egui::Vec2::ZERO;
                } else if hit(egui::Modifiers::NONE, egui::Key::Num1)
                    || hit(egui::Modifiers::SHIFT, egui::Key::Num1)
                {
                    z.fit_next = true;
                }
                if hit(egui::Modifiers::NONE, egui::Key::ArrowLeft) || hit(egui::Modifiers::SHIFT, egui::Key::ArrowLeft) {
                    z.pan.x += step;
                }
                if hit(egui::Modifiers::NONE, egui::Key::ArrowRight) || hit(egui::Modifiers::SHIFT, egui::Key::ArrowRight) {
                    z.pan.x -= step;
                }
                if hit(egui::Modifiers::NONE, egui::Key::ArrowUp) || hit(egui::Modifiers::SHIFT, egui::Key::ArrowUp) {
                    z.pan.y += step;
                }
                if hit(egui::Modifiers::NONE, egui::Key::ArrowDown) || hit(egui::Modifiers::SHIFT, egui::Key::ArrowDown) {
                    z.pan.y -= step;
                }

                // Render diagram/image from a single fixed GPU texture clipped strictly inside `canvas`.
                let painter = ui.painter_at(canvas);
                let mut painted = false;
                if let Some(nat) = z.natural_size {
                    let hint = match z.raster_scale {
                        Some(rs) => egui::load::SizeHint::Scale(rs.into()),
                        None => egui::load::SizeHint::default(),
                    };
                    if let Ok(egui::load::TexturePoll::Ready { texture }) =
                        ctx.try_load_texture(&uri, egui::TextureOptions::LINEAR, hint)
                    {
                        let img_rect = egui::Rect::from_center_size(canvas.center() + z.pan, nat * z.scale);
                        painter.image(
                            texture.id,
                            img_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        painted = true;
                    }
                }
                if !painted {
                    painter.text(
                        canvas.center(),
                        Align2::CENTER_CENTER,
                        "Loading…",
                        egui::FontId::proportional(13.0),
                        p.muted,
                    );
                    ctx.request_repaint();
                }

                // Compact single-line footer hint pinned below the canvas (never widens or overlaps).
                ui.allocate_ui_with_layout(
                    egui::vec2(canvas_w, footer_h),
                    Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        let hint = "Drag / Scroll: pan  ·  Pinch / + −: zoom  ·  1: Fit  ·  0: 100%  ·  ←↑↓→: move  ·  Esc: close";
                        ui.add(egui::Label::new(RichText::new(hint).size(11.0).color(p.faint)).truncate());
                    },
                );
            });
        if close || modal.should_close() {
            if is_svg {
                crate::mermaid::pin_zoom_uri(ctx, None);
            }
            self.image_zoom = None;
        }
    }

    pub(crate) fn drop_overlay(&self, ctx: &egui::Context) {
        if ctx.input(|i| i.raw.hovered_files.is_empty()) {
            return;
        }
        let p = theme::palette(ctx);
        let rect = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "drop".into()));
        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(90));
        let card = egui::Rect::from_center_size(rect.center(), egui::vec2(360.0, 140.0));
        painter.rect_filled(card, CornerRadius::same(16), p.surface);
        painter.rect_stroke(card, CornerRadius::same(16), Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
        painter.text(card.center() - egui::vec2(0.0, 18.0), Align2::CENTER_CENTER, icon::IMAGE, egui::FontId::proportional(30.0), p.accent);
        let text = if self.note.is_some() { "Drop images to add them to this note" } else { "Open a note to add images" };
        painter.text(card.center() + egui::vec2(0.0, 24.0), Align2::CENTER_CENTER, text, egui::FontId::proportional(14.0), p.text);
    }
}

/// Lays content out in a centered column of readable width.
pub fn centered<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    let column = width.min(READABLE_WIDTH);
    let pad = ((width - column) / 2.0).max(0.0);
    ui.horizontal_top(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(column);
            add(ui)
        })
        .inner
    })
    .inner
}

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Swatches for each text colour, and "No colour". Returns the chosen command.
fn color_menu(ui: &mut Ui) -> Option<Op> {
    let p = theme::palette(ui.ctx());
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for name in scrap_core::colors::NAMES {
            let color = p.text_color(name).unwrap_or(p.text);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(6), p.hover);
            }
            ui.painter().circle_filled(rect.center(), 9.0, color);
            let label = format!("{}{}", name[..1].to_uppercase(), &name[1..]);
            if resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                chosen = Some(Op::Color(Some(name)));
            }
        }
    });
    ui.add_space(2.0);
    if widgets::menu_item(ui, icon::PROHIBIT, "No colour").clicked() {
        chosen = Some(Op::Color(None));
    }
    chosen
}

/// `a` blended towards `b` by `t` (0-1).
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Everything markdown can do that the toolbar's buttons don't.
fn formatting_menu(ui: &mut Ui) -> Option<Op> {
    ui.set_min_width(210.0);
    let mut chosen = None;
    let headings = [
        (icon::TEXT_H_ONE, "Heading 1"),
        (icon::TEXT_H_TWO, "Heading 2"),
        (icon::TEXT_H_THREE, "Heading 3"),
        (icon::TEXT_H_FOUR, "Heading 4"),
        (icon::TEXT_H_FIVE, "Heading 5"),
        (icon::TEXT_H_SIX, "Heading 6"),
    ];
    for (level, (glyph, label)) in headings.into_iter().enumerate() {
        if widgets::menu_item(ui, glyph, label).clicked() {
            chosen = Some(Op::HeadingLevel(level + 1));
        }
    }
    ui.separator();
    let others = [
        (icon::LIST_NUMBERS, "Numbered list", Op::NumberedList),
        (icon::TABLE, "Table", Op::Table),
        (icon::MINUS, "Divider line", Op::Rule),
        (icon::CODE_BLOCK, "Code block", Op::CodeBlock),
        (icon::LINK, "Web link", Op::Link),
        (icon::ASTERISK, "Footnote", Op::Footnote),
    ];
    for (glyph, label, op) in others {
        if widgets::menu_item(ui, glyph, label).clicked() {
            chosen = Some(op);
        }
    }
    chosen
}

/// A note's actions, for its ⋯ menu and its right-click menu in the sidebar. `open` adds
/// the ones that act on the note being edited.
#[allow(clippy::too_many_arguments)]
pub(crate) fn note_menu(
    ui: &mut Ui,
    rel: &str,
    pinned: bool,
    color: Option<&str>,
    open: bool,
    word_wrap: bool,
    cfg: &crate::app::NoteMenuItems,
    actions: &mut Vec<Action>,
) {
    ui.set_min_width(230.0);
    let r = || rel.to_string();
    let mut shown_any = false;
    let sep_if_needed = |ui: &mut Ui, shown: bool| {
        if shown {
            ui.separator();
        }
    };

    // Group 1: Pin, tags, background colour
    let has_g1 = cfg.pin || cfg.tags || cfg.color;
    if has_g1 {
        if cfg.pin {
            let (pin_glyph, pin_label) = if pinned { (icon::PUSH_PIN_SLASH, "Unpin") } else { (icon::PUSH_PIN, "Pin to top") };
            item(ui, actions, pin_glyph, pin_label, Action::TogglePin(r()));
        }
        if cfg.tags {
            item(ui, actions, icon::TAG, "Tags…", Action::EditTags(r()));
        }
        if cfg.color {
            // Background colour: swatches, the current one ringed.
            let p = theme::palette(ui.ctx());
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new(icon::PAINT_BUCKET).color(p.muted));
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                for name in scrap_core::colors::NAMES {
                    let c = p.text_color(name).unwrap_or(p.text);
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
                    ui.painter().circle_filled(rect.center(), 7.0, c);
                    if color == Some(name) {
                        ui.painter().circle_stroke(rect.center(), 9.0, Stroke::new(1.5, p.text));
                    }
                    let tip = format!("{}{} background", name[..1].to_uppercase(), &name[1..]);
                    if resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        actions.push(Action::SetColor(rel.to_string(), Some(name)));
                        ui.close();
                    }
                }
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
                ui.painter().circle_stroke(rect.center(), 6.5, Stroke::new(1.2, p.faint));
                ui.painter().line_segment([rect.center() + egui::vec2(-4.5, 4.5), rect.center() + egui::vec2(4.5, -4.5)], Stroke::new(1.2, p.faint));
                if resp.on_hover_text("No background colour").clicked() {
                    actions.push(Action::SetColor(rel.to_string(), None));
                    ui.close();
                }
            });
            ui.add_space(2.0);
        }
        shown_any = true;
    }

    // Group 2: Organize
    let has_g2 = cfg.rename || cfg.duplicate || cfg.move_to || cfg.copy_to;
    if has_g2 {
        sep_if_needed(ui, shown_any);
        if cfg.rename {
            item(ui, actions, icon::PENCIL_SIMPLE, "Rename…", Action::Rename(r()));
        }
        if cfg.duplicate {
            item(ui, actions, icon::COPY_SIMPLE, "Duplicate", Action::Duplicate(r()));
        }
        if cfg.move_to {
            item(ui, actions, icon::FOLDER_SIMPLE, "Move to…", Action::Move(r()));
        }
        if cfg.copy_to {
            item(ui, actions, icon::COPY, "Copy to…", Action::CopyTo(r()));
        }
        shown_any = true;
    }

    // Group 3: Open-note actions
    let has_g3 = open && (cfg.word_wrap || cfg.attachments || cfg.copy_markdown);
    if has_g3 {
        sep_if_needed(ui, shown_any);
        if cfg.word_wrap {
            let wrap_label = if word_wrap { "Word wrap: On" } else { "Word wrap: Off" };
            item(ui, actions, icon::ARROW_BEND_DOWN_LEFT, wrap_label, Action::ToggleWordWrap);
        }
        if cfg.attachments {
            item(ui, actions, icon::IMAGE, "Add images…", Action::AddImages(None));
            item(ui, actions, icon::PAPERCLIP, "Attach files…", Action::AttachFiles(None));
        }
        if cfg.copy_markdown {
            item(ui, actions, icon::CLIPBOARD_TEXT, "Copy as markdown", Action::CopyNote);
        }
        shown_any = true;
    }

    // Group 4: Export, copy paths/links, open externally
    let has_g4 = cfg.export_md
        || cfg.export_txt
        || cfg.copy_path
        || cfg.copy_relative_path
        || cfg.copy_wiki_link
        || cfg.open_external
        || cfg.reveal;
    if has_g4 {
        sep_if_needed(ui, shown_any);
        if cfg.export_md {
            item(ui, actions, icon::FILE_MD, "Export as markdown…", Action::Export(r(), false));
        }
        if cfg.export_txt {
            item(ui, actions, icon::FILE_TXT, "Export as text…", Action::Export(r(), true));
        }
        if cfg.copy_path {
            item(ui, actions, icon::COPY, "Copy path", Action::CopyPath(r()));
        }
        if cfg.copy_relative_path {
            item(ui, actions, icon::COPY_SIMPLE, "Copy relative path", Action::CopyRelativePath(r()));
        }
        if cfg.copy_wiki_link {
            item(ui, actions, icon::BRACKETS_SQUARE, "Copy wiki link", Action::CopyWikiLink(r()));
        }
        if cfg.open_external {
            item(ui, actions, icon::ARROW_SQUARE_OUT, "Open in default app", Action::OpenExternal(r()));
        }
        if cfg.reveal {
            item(ui, actions, icon::ARROW_SQUARE_OUT, "Show in file manager", Action::Reveal(r()));
        }
        shown_any = true;
    }

    // Group 5: Danger
    if cfg.trash {
        sep_if_needed(ui, shown_any);
        if widgets::menu_item_ex(ui, icon::TRASH, "Move to trash", None, true).clicked() {
            actions.push(Action::Delete(r()));
            ui.close();
        }
        shown_any = true;
    }

    if !shown_any {
        item(ui, actions, icon::GEAR_SIX, "Customize menu…", Action::OpenMenuSettings);
    }
}

fn item(ui: &mut Ui, actions: &mut Vec<Action>, glyph: &str, label: &str, action: Action) {
    if widgets::menu_item(ui, glyph, label).clicked() {
        actions.push(action);
        ui.close();
    }
}

/// Zooms around `anchor` (relative to canvas center), keeping the point under the cursor fixed.
fn zoom_around(pan: egui::Vec2, old_scale: f32, factor: f32, anchor: Option<egui::Vec2>) -> (f32, egui::Vec2) {
    let new_scale = (old_scale * factor).clamp(0.1, 6.0);
    let ratio = new_scale / old_scale;
    let next_pan = match anchor {
        Some(rel_to_center) => {
            let rel = rel_to_center - pan;
            pan - rel * (ratio - 1.0)
        }
        None => pan * ratio,
    };
    (new_scale, next_pan)
}

fn fit_scale(canvas: egui::Vec2, natural: egui::Vec2) -> f32 {
    if natural.x <= 0.0 || natural.y <= 0.0 {
        return 1.0;
    }
    let avail = (canvas - egui::vec2(32.0, 32.0)).max(egui::vec2(32.0, 32.0));
    (avail.x / natural.x).min(avail.y / natural.y).clamp(0.1, 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_around_keeps_anchor_fixed() {
        let pan = egui::vec2(20.0, -10.0);
        let anchor = egui::vec2(100.0, 50.0);
        let (old_s, factor) = (1.0, 2.0);
        let (new_s, new_pan) = zoom_around(pan, old_s, factor, Some(anchor));
        assert!((new_s - 2.0).abs() < 1e-5);
        let world_before = (anchor - pan) / old_s;
        let world_after = (anchor - new_pan) / new_s;
        assert!((world_before - world_after).length() < 1e-4);
    }

    #[test]
    fn fits_wide_and_tall_diagrams() {
        let canvas = egui::vec2(1032.0, 632.0); // avail 1000 x 600
        assert!((fit_scale(canvas, egui::vec2(2000.0, 500.0)) - 0.5).abs() < 1e-4);
        assert!((fit_scale(canvas, egui::vec2(500.0, 1200.0)) - 0.5).abs() < 1e-4);
    }
}

//! Full pages in the main area: welcome, nothing open, trash and settings, plus the
//! links panel.

use crate::app::{Action, App, MenuConfig, OpenIn, Page, RightTab, SettingsTab, ThemeChoice};
use crate::layout::centered;
use crate::theme::{self, icon};
use crate::time;
use crate::vault;
use crate::widgets::{self, Kind, Row};
use eframe::egui::{self, Align, Align2, CornerRadius, FontId, Layout, Margin, RichText, ScrollArea, Ui};

impl App {
    pub(crate) fn welcome_ui(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space((ui.available_height() * 0.16).max(32.0));
            ui.vertical_centered(|ui| {
                ui.set_max_width(440.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(18), p.accent);
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, icon::NOTE_PENCIL, FontId::proportional(32.0), p.on_accent);
                ui.add_space(18.0);
                ui.label(RichText::new("KartaMD").family(theme::semibold()).size(30.0));
                ui.add_space(4.0);
                ui.label(RichText::new("Plain markdown notes in a folder, synced with git.").size(15.0).color(p.muted));
                ui.add_space(28.0);

                centered_row(ui, |ui| {
                    if widgets::button(ui, Kind::Primary, icon::FOLDER_OPEN, "Open a folder").clicked() {
                        self.actions.push(Action::OpenVault);
                    }
                    ui.add_space(6.0);
                    let clone = widgets::button_ex(ui, Kind::Secondary, icon::DOWNLOAD_SIMPLE, "Clone from git", self.git.available);
                    if clone.clicked() {
                        self.actions.push(Action::CloneVault);
                    }
                });
                if self.git.busy == Some("clone") {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.add_space(ui.available_width() / 2.0 - 50.0);
                        ui.spinner();
                        ui.label("Cloning…");
                    });
                }
                if !self.s.recent.is_empty() {
                    ui.add_space(36.0);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        widgets::section_label(ui, "Recent vaults");
                        for path in self.s.recent.clone() {
                            let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                            let full = path.display().to_string();
                            let mut row = Row::new(icon::FOLDER_SIMPLE, &name);
                            row.tint = Some(p.yellow);
                            row.detail = Some(&full);
                            row.height = 34.0;
                            if widgets::row(ui, row).on_hover_text(&full).clicked() {
                                self.open_vault(path);
                            }
                        }
                    });
                }
            });
        });
    }

    pub(crate) fn empty_ui(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.empty_contents(ui));
    }

    fn empty_contents(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                self.sidebar_toggle(ui);
            });
        });
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.22).max(24.0));
            ui.label(RichText::new(icon::NOTE_BLANK).size(52.0).color(p.faint));
            ui.add_space(12.0);
            ui.label(RichText::new("No note open").family(theme::semibold()).size(20.0));
            ui.add_space(4.0);
            ui.label(RichText::new("Pick a note on the left, or start a new one.").color(p.muted));
            ui.add_space(20.0);
            centered_row(ui, |ui| {
                if widgets::button(ui, Kind::Primary, icon::NOTE_PENCIL, "New note").clicked() {
                    self.actions.push(Action::NewNote(String::new()));
                }
                ui.add_space(6.0);
                if widgets::button(ui, Kind::Secondary, icon::MAGNIFYING_GLASS, "Search").clicked() {
                    self.actions.push(Action::Search);
                }
            });
            ui.add_space(36.0);
            let width = ui.available_width().min(440.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - width) / 2.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    widgets::card(ui, shortcuts);
                });
            });
        });
    }

    /// Title row for a page, with the sidebar toggle.
    fn page_header(&mut self, ui: &mut Ui, title: &str, subtitle: &str, right: impl FnOnce(&mut Self, &mut Ui)) {
        let p = theme::palette(ui.ctx());
        ui.horizontal(|ui| {
            self.sidebar_toggle(ui);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).family(theme::semibold()).size(24.0));
                if !subtitle.is_empty() {
                    ui.label(RichText::new(subtitle).color(p.muted));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, icon::X, "Close (Esc)").clicked() {
                    self.actions.push(Action::Page(Page::Notes));
                }
                right(self, ui);
            });
        });
        ui.add_space(18.0);
    }

    pub(crate) fn trash_ui(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin::symmetric(28, 26)).show(ui, |ui| {
                centered(ui, |ui| {
                    let has_items = !self.trash.is_empty();
                    self.page_header(ui, "Trash", "Deleted notes and folders. The trash stays on this device and isn't synced.", |app, ui| {
                        if has_items && widgets::button(ui, Kind::Danger, icon::TRASH, "Empty trash").clicked() {
                            app.actions.push(Action::EmptyTrash);
                        }
                    });
                    if self.trash.is_empty() {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(icon::TRASH).size(48.0).color(p.faint));
                            ui.add_space(8.0);
                            ui.label(RichText::new("Trash is empty").family(theme::semibold()).size(17.0));
                            ui.label(RichText::new("Deleted notes and folders show up here, ready to restore.").color(p.muted));
                        });
                        return;
                    }
                    for item in self.trash.clone() {
                        widgets::card(ui, |ui| {
                            ui.horizontal(|ui| {
                                let glyph = if item.is_dir { icon::FOLDER_SIMPLE } else { icon::FILE_TEXT };
                                ui.label(RichText::new(glyph).size(20.0).color(p.muted));
                                ui.add_space(4.0);
                                ui.vertical(|ui| {
                                    let name = item.original.rsplit('/').next().unwrap_or(&item.original);
                                    let name = if item.is_dir { name } else { name.strip_suffix(".md").unwrap_or(name) };
                                    ui.label(RichText::new(name).family(theme::semibold()));
                                    let from = vault::parent(&item.original);
                                    let mut detail = format!("From {}", if from.is_empty() { "Notes" } else { from });
                                    let ago = time::ago(item.deleted);
                                    if !ago.is_empty() {
                                        detail += &format!("  ·  deleted {ago}");
                                    }
                                    ui.label(RichText::new(detail).size(12.5).color(p.muted));
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if widgets::icon_button(ui, icon::TRASH, "Delete forever").clicked() {
                                        self.actions.push(Action::DeleteForever(item.name.clone()));
                                    }
                                    if widgets::button(ui, Kind::Secondary, icon::ARROW_COUNTER_CLOCKWISE, "Restore").clicked() {
                                        self.actions.push(Action::Restore(item.name.clone()));
                                    }
                                });
                            });
                        });
                        ui.add_space(8.0);
                    }
                });
            });
        });
    }

    pub(crate) fn settings_ui(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin::symmetric(28, 26)).show(ui, |ui| {
                centered(ui, |ui| {
                    self.page_header(ui, "Settings", "", |_, _| {});
                    let mut tab = self.settings_tab;
                    let tabs = [
                        (SettingsTab::General, icon::GEAR_SIX, "General"),
                        (SettingsTab::UiMenus, icon::LIST_DASHES, "UI & Menus"),
                        (SettingsTab::Sync, icon::GIT_BRANCH, "Sync & Updates"),
                    ];
                    if widgets::segmented(ui, &mut tab, &tabs) {
                        self.settings_tab = tab;
                    }
                    ui.add_space(6.0);

                    match self.settings_tab {
                        SettingsTab::General => {
                            section(ui, "Appearance");
                            widgets::card(ui, |ui| {
                                ui.label("Theme");
                                ui.add_space(8.0);
                                let dark = ui.ctx().theme() == egui::Theme::Dark;
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                                    for t in theme::ThemeName::ALL {
                                        if theme_swatch(ui, t, t == self.s.color_theme, dark).clicked() {
                                            self.s.color_theme = t;
                                            theme::apply(ui.ctx(), t);
                                        }
                                    }
                                });
                                ui.add_space(12.0);
                                setting_row(ui, "Mode", "Light or dark version of the theme.", |ui| {
                                    let mut theme = self.s.theme;
                                    let options = [
                                        (ThemeChoice::System, icon::DESKTOP, "System"),
                                        (ThemeChoice::Light, icon::SUN, "Light"),
                                        (ThemeChoice::Dark, icon::MOON, "Dark"),
                                    ];
                                    if widgets::segmented(ui, &mut theme, &options) {
                                        self.s.theme = theme;
                                        self.apply_theme();
                                    }
                                });
                                ui.add_space(10.0);
                                setting_row(ui, "Text size", "For notes in the editor and reader.", |ui| {
                                    ui.add(egui::Slider::new(&mut self.s.font_size, 12.0..=24.0).step_by(1.0).fixed_decimals(0).suffix(" px"));
                                });
                            });

                            section(ui, "Editor");
                            widgets::card(ui, |ui| {
                                setting_row(ui, "Open notes in", "", |ui| {
                                    let mut open_in = self.s.open_in;
                                    let options = [
                                        (OpenIn::Last, "", "Last used"),
                                        (OpenIn::Edit, icon::PENCIL_SIMPLE, "Edit"),
                                        (OpenIn::Read, icon::BOOK_OPEN, "Read"),
                                    ];
                                    if widgets::segmented(ui, &mut open_in, &options) {
                                        self.s.open_in = open_in;
                                    }
                                });
                                ui.add_space(10.0);
                                widgets::switch(ui, &mut self.s.show_links, "Links panel", "Backlinks and links of the open note, on the right.");
                                ui.add_space(10.0);
                                widgets::switch(
                                    ui,
                                    &mut self.s.word_wrap,
                                    "Word wrap",
                                    "Wrap long lines to fit the window instead of scrolling horizontally.",
                                );
                                ui.add_space(10.0);
                                widgets::switch(
                                    ui,
                                    &mut self.s.readable_width,
                                    "Readable line length",
                                    "Center notes in a 760 px column. Turn off to use the full window width.",
                                );
                                ui.add_space(10.0);
                                if widgets::switch(
                                    ui,
                                    &mut self.s.render_mermaid,
                                    "Render Mermaid diagrams",
                                    "Draw ```mermaid code blocks as diagrams in Read and Split view.",
                                ) && !self.s.render_mermaid
                                {
                                    crate::mermaid::clear_all(ui.ctx());
                                }
                                ui.add_space(10.0);
                                widgets::switch(
                                    ui,
                                    &mut self.s.show_tabs,
                                    "Show tabs",
                                    "Keep multiple notes open in a tab bar above the note.",
                                );
                                if self.s.show_tabs {
                                    ui.add_space(10.0);
                                    if widgets::switch(
                                        ui,
                                        &mut self.s.preview_tabs,
                                        "Preview tab on single click",
                                        "Single-click reuses one temporary tab (italic). Double-click or edit to keep it open.",
                                    ) && !self.s.preview_tabs
                                    {
                                        self.preview_tab = None;
                                    }
                                }
                                #[cfg(target_os = "macos")]
                                {
                                    ui.add_space(10.0);
                                    widgets::switch(
                                        ui,
                                        &mut self.s.keep_in_dock,
                                        "Keep running in Dock",
                                        "Closing the window hides KartaMD in the Dock instead of quitting. Use Cmd+Q to quit.",
                                    );
                                }
                                ui.add_space(10.0);
                                setting_row(ui, "Daily notes folder", "Leave empty to save daily notes at the vault root.", |ui| {
                                    ui.set_width(180.0);
                                    widgets::input(ui, &mut self.s.daily_folder, "Daily");
                                });
                            });

                            section(ui, "Keyboard shortcuts");
                            widgets::card(ui, shortcuts);
                            ui.add_space(12.0);
                            ui.label(RichText::new(format!("KartaMD {}", crate::update::current_version().unwrap_or("(development build)"))).size(12.0).color(p.faint));
                        }
                        SettingsTab::UiMenus => self.menus_settings(ui),
                        SettingsTab::Sync => {
                            section(ui, "Repositories");
                            widgets::card(ui, |ui| self.repos_settings(ui));

                            section(ui, "Sync");
                            widgets::card(ui, |ui| self.sync_settings(ui));

                            section(ui, "Updates");
                            widgets::card(ui, |ui| self.update_settings(ui));
                        }
                    }
                });
            });
        });
    }

    fn menus_settings(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 160.0).max(200.0));
                ui.add(
                    egui::Label::new(
                        RichText::new("Choose which actions appear in each menu. Hidden items stay disabled until you turn them back on.")
                            .size(12.5)
                            .color(p.muted),
                    )
                    .wrap(),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, Kind::Secondary, icon::ARROW_COUNTER_CLOCKWISE, "Reset defaults").clicked() {
                    self.s.menus = MenuConfig::default();
                }
            });
        });

        section(ui, "Note menus");
        widgets::card(ui, |ui| {
            let ctx = &mut self.s.menus.note_context;
            let hdr = &mut self.s.menus.note_header;
            egui::Grid::new("note_menu_cfg").num_columns(3).striped(true).spacing([28.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new("Action").family(theme::semibold()).size(12.5).color(p.muted));
                ui.label(RichText::new("Right-click").family(theme::semibold()).size(12.5).color(p.muted));
                ui.label(RichText::new("Note ⋯").family(theme::semibold()).size(12.5).color(p.muted));
                ui.end_row();

                let shared: [(&str, &mut bool, &mut bool); 15] = [
                    ("Pin to top", &mut ctx.pin, &mut hdr.pin),
                    ("Tags…", &mut ctx.tags, &mut hdr.tags),
                    ("Background colour", &mut ctx.color, &mut hdr.color),
                    ("Rename…", &mut ctx.rename, &mut hdr.rename),
                    ("Duplicate", &mut ctx.duplicate, &mut hdr.duplicate),
                    ("Move to…", &mut ctx.move_to, &mut hdr.move_to),
                    ("Copy to…", &mut ctx.copy_to, &mut hdr.copy_to),
                    ("Export as markdown…", &mut ctx.export_md, &mut hdr.export_md),
                    ("Export as text…", &mut ctx.export_txt, &mut hdr.export_txt),
                    ("Copy path", &mut ctx.copy_path, &mut hdr.copy_path),
                    ("Copy relative path", &mut ctx.copy_relative_path, &mut hdr.copy_relative_path),
                    ("Copy wiki link", &mut ctx.copy_wiki_link, &mut hdr.copy_wiki_link),
                    ("Open in default app", &mut ctx.open_external, &mut hdr.open_external),
                    ("Show in file manager", &mut ctx.reveal, &mut hdr.reveal),
                    ("Move to trash", &mut ctx.trash, &mut hdr.trash),
                ];
                for (label, c, h) in shared {
                    ui.label(label);
                    ui.checkbox(c, "");
                    ui.checkbox(h, "");
                    ui.end_row();
                }

                let open_only: [(&str, &mut bool); 3] = [
                    ("Word wrap toggle", &mut hdr.word_wrap),
                    ("Add images / Attach files…", &mut hdr.attachments),
                    ("Copy as markdown", &mut hdr.copy_markdown),
                ];
                for (label, h) in open_only {
                    ui.label(label);
                    ui.label(RichText::new("—").color(p.faint));
                    ui.checkbox(h, "");
                    ui.end_row();
                }
            });
        });

        section(ui, "Folder right-click menu");
        widgets::card(ui, |ui| {
            let f = &mut self.s.menus.folder_context;
            let items: [(&str, &mut bool); 9] = [
                ("New note here", &mut f.new_note),
                ("New folder here", &mut f.new_folder),
                ("Rename…", &mut f.rename),
                ("Move to…", &mut f.move_to),
                ("Copy path", &mut f.copy_path),
                ("Copy relative path", &mut f.copy_relative_path),
                ("Show in file manager", &mut f.reveal),
                ("Open in terminal", &mut f.open_terminal),
                ("Move to trash", &mut f.trash),
            ];
            egui::Grid::new("folder_menu_cfg").num_columns(2).spacing([48.0, 6.0]).show(ui, |ui| {
                for (i, (label, flag)) in items.into_iter().enumerate() {
                    ui.checkbox(flag, label);
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        });

        section(ui, "Vault header menu");
        widgets::card(ui, |ui| {
            let vh = &mut self.s.menus.vault_header;
            let items: [(&str, &mut bool); 4] = [
                ("Copy path", &mut vh.copy_path),
                ("Show in file manager", &mut vh.reveal),
                ("Open in terminal", &mut vh.open_terminal),
                ("Reload from disk", &mut vh.reload),
            ];
            egui::Grid::new("vault_menu_cfg").num_columns(2).spacing([48.0, 6.0]).show(ui, |ui| {
                for (i, (label, flag)) in items.into_iter().enumerate() {
                    ui.checkbox(flag, label);
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        });
    }

    fn update_settings(&mut self, ui: &mut Ui) {
        use crate::update::State;
        let p = theme::palette(ui.ctx());
        let Some(version) = crate::update::current_version() else {
            ui.label(RichText::new("This is a development build, so it doesn't update itself.").color(p.muted));
            return;
        };
        widgets::switch(ui, &mut self.s.check_updates, "Check for updates automatically", "Looks for a new release when KartaMD starts.");
        ui.add_space(10.0);
        let (status, failed) = match &self.updater.state {
            State::Idle => ("Not checked yet.".to_string(), false),
            State::Checking => ("Checking for updates…".to_string(), false),
            State::UpToDate => ("You're on the latest version.".to_string(), false),
            State::Available(r) => match r.manual_reason() {
                None => (format!("Version {} is available.", r.version), false),
                Some(why) => (format!("Version {} is available. {why}", r.version), false),
            },
            State::Installing(v) => (format!("Downloading and installing {v}…"), false),
            State::Ready(r) => (format!("Version {} is installed. Restart KartaMD to start using it.", r.version), false),
            State::Handoff(message) => (message.clone(), false),
            State::Failed(message) => (message.clone(), true),
        };
        let label = format!("KartaMD {version}");
        let help = if failed { format!("{} {status}", icon::WARNING_CIRCLE) } else { status };
        let mut actions = Vec::new();
        setting_row(ui, &label, &help, |ui| match &self.updater.state {
            State::Checking | State::Installing(_) => {
                ui.spinner();
            }
            State::Available(r) => {
                if r.installable() {
                    if widgets::button(ui, Kind::Primary, icon::DOWNLOAD_SIMPLE, "Update now").clicked() {
                        actions.push(Action::InstallUpdate);
                    }
                } else if widgets::button(ui, Kind::Primary, icon::ARROW_SQUARE_OUT, "Download").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&r.page));
                }
                if widgets::button(ui, Kind::Ghost, "", "What's new").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&r.page));
                }
            }
            State::Ready(_) => {
                if widgets::button(ui, Kind::Primary, icon::ARROW_CLOCKWISE, "Restart now").clicked() {
                    actions.push(Action::RestartForUpdate);
                }
            }
            _ => {
                if widgets::button(ui, Kind::Secondary, icon::ARROWS_CLOCKWISE, "Check now").clicked() {
                    actions.push(Action::CheckUpdates);
                }
            }
        });
        self.actions.extend(actions);
    }

    /// Every vault in the switcher, with the current one marked; switch, remove or add.
    fn repos_settings(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        ui.label(
            RichText::new("Each repository is its own folder of notes with its own git remote. Switch between them here or from the vault menu at the top of the sidebar.")
                .size(12.5)
                .color(p.muted),
        );
        ui.add_space(10.0);
        let current = self.vault.as_ref().map(|v| v.root.clone());
        for repo in self.s.repos.clone() {
            let is_current = current.as_ref() == Some(&repo.path);
            let remote = if repo.url.is_empty() { "No git remote".to_string() } else { repo.url.clone() };
            let help = format!("{remote}\n{}", repo.path.display());
            ui.horizontal(|ui| {
                let glyph = if repo.url.is_empty() { icon::FOLDER_SIMPLE } else { icon::GIT_BRANCH };
                let color = if is_current { p.aqua } else { p.yellow };
                ui.label(RichText::new(glyph).size(18.0).color(color));
                setting_row(ui, &repo.name(), &help, |ui| {
                    if is_current {
                        ui.label(RichText::new(format!("{}  Current", icon::CHECK)).color(p.green));
                    } else {
                        if widgets::icon_button(ui, icon::X, "Remove from the list (the folder stays on disk)").clicked() {
                            self.actions.push(Action::RemoveRepo(repo.path.clone()));
                        }
                        if widgets::button(ui, Kind::Secondary, icon::ARROWS_LEFT_RIGHT, "Switch").clicked() {
                            self.actions.push(Action::SwitchRepo(repo.path.clone()));
                        }
                    }
                });
            });
            ui.add_space(8.0);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, Kind::Secondary, icon::DOWNLOAD_SIMPLE, "Add from git…").clicked() {
                self.actions.push(Action::CloneVault);
            }
            if widgets::button(ui, Kind::Secondary, icon::FOLDER_OPEN, "Add a folder…").clicked() {
                self.actions.push(Action::OpenVault);
            }
            if widgets::button(ui, Kind::Ghost, icon::ARROW_SQUARE_OUT, "Show in file manager").clicked() {
                self.actions.push(Action::Reveal(String::new()));
            }
        });
    }

    fn sync_settings(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        if !self.git.available {
            ui.label(RichText::new(format!("{}  git wasn't found", icon::WARNING_CIRCLE)).color(ui.visuals().warn_fg_color));
            ui.label(RichText::new("Install git to sync this vault with GitHub or any other git remote.").color(p.muted));
            return;
        }
        let Some(st) = self.git.status.clone() else {
            ui.spinner();
            return;
        };
        let busy = self.git.busy.is_some();
        if !st.is_repo {
            ui.label("This vault isn't a git repository yet.");
            ui.label(
                RichText::new("Turn it into one to keep a history of your notes and sync them to GitHub or any git server.")
                    .color(p.muted),
            );
            ui.add_space(10.0);
            if widgets::button_ex(ui, Kind::Primary, icon::GIT_BRANCH, "Set up git", !busy).clicked() {
                self.git.init(&self.ctx);
            }
            return;
        }

        setting_row(ui, "Remote", st.remote.as_deref().unwrap_or("None yet: add one to sync with GitHub or another server."), |ui| {
            let label = if st.remote.is_some() { "Change…" } else { "Add remote…" };
            if widgets::button(ui, Kind::Secondary, "", label).clicked() {
                self.dialog = Some(crate::app::Dialog::Remote { url: st.remote.clone().unwrap_or_default() });
            }
        });
        ui.add_space(8.0);
        let mut status = vec![format!("Branch {}", st.branch)];
        if st.changes > 0 {
            status.push(format!("{} unsynced change{}", st.changes, if st.changes == 1 { "" } else { "s" }));
        }
        if st.ahead > 0 {
            status.push(format!("{} to push", st.ahead));
        }
        if st.behind > 0 {
            status.push(format!("{} to pull", st.behind));
        }
        if let Some(t) = self.synced_at {
            status.push(format!("synced {}", time::ago(t)));
        }
        setting_row(ui, "Status", &status.join("  ·  "), |ui| {
            let label = if busy { "Syncing…" } else { "Sync now" };
            if widgets::button_ex(ui, Kind::Primary, icon::ARROWS_CLOCKWISE, label, !busy && st.remote.is_some()).clicked() {
                self.actions.push(Action::Sync);
            }
        });
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        setting_row(ui, "Sync automatically", "Minutes between syncs; 0 turns it off.", |ui| {
            ui.add(egui::Slider::new(&mut self.s.auto_sync_minutes, 0..=120).suffix(" min"));
        });
        ui.add_space(6.0);
        widgets::switch(ui, &mut self.s.sync_on_open, "Sync when the vault opens", "");
        ui.add_space(6.0);
        widgets::switch(ui, &mut self.s.sync_on_close, "Sync when closing KartaMD", "");
        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Uses your installed git and its credentials (SSH keys, credential manager). If the same note \
                 changed on two devices, both versions are kept: yours stays put and the other is saved as \
                 \"Note (conflict).md\".",
            )
            .size(12.5)
            .color(p.muted),
        );
    }

    pub(crate) fn links_ui(&mut self, ui: &mut Ui) {
        let p = theme::palette(ui.ctx());
        let (Some(v), Some(n)) = (&self.vault, &mut self.note) else { return };
        let rel = n.rel.clone();
        let d = n.ensure_derived();
        let cached_headings = d.headings.clone();
        let cached_links = d.links.clone();
        let key = (rel.clone(), v.generation);
        if self.backlinks_key != key {
            self.backlinks = v.index_of(&rel).map(|i| v.backlinks(i)).unwrap_or_default();
            self.backlinks_key = key;
        }
        let mut actions = Vec::new();
        ui.horizontal(|ui| {
            let mut tab = self.s.right_tab;
            let options = [
                (RightTab::Links, icon::LINK_SIMPLE, "Links"),
                (RightTab::Outline, icon::LIST_DASHES, "Outline"),
            ];
            if widgets::segmented(ui, &mut tab, &options) {
                self.s.right_tab = tab;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, icon::X, "Close").clicked() {
                    self.s.show_links = false;
                }
            });
        });
        ui.add_space(8.0);
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if self.s.right_tab == RightTab::Outline {
                if cached_headings.is_empty() {
                    ui.label(RichText::new("No headings in this note yet. Add # Headings to build an outline.").color(p.muted));
                }
                for h in &cached_headings {
                    let level_tag = format!("H{}", h.level);
                    let mut row = Row::new(icon::HASH, &h.title);
                    row.indent = h.level.saturating_sub(1) as f32 * 12.0;
                    row.tint = Some(p.yellow);
                    row.detail = Some(&level_tag);
                    if widgets::row(ui, row).on_hover_text("Jump to section").clicked() {
                        actions.push(Action::JumpToHeading(h.byte_offset, h.index));
                    }
                }
                return;
            }
            widgets::section_label(ui, "Linked from");
            if self.backlinks.is_empty() {
                ui.label(RichText::new("No notes link here yet.").color(p.muted));
            }
            for &i in &self.backlinks {
                let note = &v.notes[i];
                let folder = vault::parent(&note.rel);
                let mut row = Row::new(icon::FILE_TEXT, &note.name);
                row.tint = Some(p.blue);
                row.detail = (!folder.is_empty()).then_some(folder);
                if widgets::row(ui, row).clicked() {
                    actions.push(Action::OpenPreview(note.rel.clone()));
                }
            }
            ui.add_space(14.0);
            widgets::section_label(ui, "Links in this note");
            if cached_links.is_empty() {
                ui.label(RichText::new("Link to another note with [[Note name]].").color(p.muted));
            }
            for link in &cached_links {
                let exists = v.resolve(link).is_some();
                let mut row = Row::new(if exists { icon::FILE_TEXT } else { icon::FILE_DASHED }, link);
                row.tint = Some(if exists { p.aqua } else { p.faint });
                row.detail = (!exists).then_some("create");
                let resp = widgets::row(ui, row);
                let hint = if exists { "Open" } else { "Not created yet; click to create it" };
                if resp.on_hover_text(hint).clicked() {
                    actions.push(Action::Link(format!("wiki:{link}")));
                }
            }
        });
        self.actions.extend(actions);
        let _ = Page::Notes;
    }
}

/// A row of widgets centred horizontally. The row is measured on the first frame and
/// centred from then on, which egui's immediate mode needs for content of unknown width.
fn centered_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let id = ui.id().with(("centered-row", ui.next_auto_id()));
    let width: f32 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(0.0);
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
        let start = ui.cursor().left();
        add(ui);
        let used = ui.min_rect().right() - start;
        if (used - width).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_discard("centering");
        }
    });
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    widgets::section_label(ui, title);
    ui.add_space(2.0);
}

/// Label (and optional help) on the left, a control on the right.
fn setting_row(ui: &mut Ui, label: &str, help: &str, control: impl FnOnce(&mut Ui)) {
    let p = theme::palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() - 300.0).max(160.0));
            ui.label(label);
            if !help.is_empty() {
                ui.add(egui::Label::new(RichText::new(help).size(12.5).color(p.muted)).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

fn shortcuts(ui: &mut Ui) {
    let p = theme::palette(ui.ctx());
    let keys = [
        ("Ctrl K", "Search notes"),
        ("Ctrl W", "Close active tab"),
        ("Ctrl Tab", "Preview & switch open tabs"),
        ("Ctrl Shift O", "Open tabs list"),
        ("Ctrl Shift [ / ]", "Previous / next tab"),
        ("Ctrl Alt Shift ← / →", "Move active tab left / right"),
        ("Ctrl Shift T", "Reopen closed tab"),
        ("Ctrl 1–9", "Switch to tab 1–9"),
        ("Ctrl F", "Find in note"),
        ("Ctrl H", "Find and replace"),
        ("Ctrl Shift D", "Today's daily note"),
        ("Ctrl N", "New note"),
        ("Ctrl Shift N", "New folder"),
        ("Ctrl E", "Switch between Edit and Read"),
        ("Ctrl B / Ctrl I", "Bold / italic"),
        ("Ctrl \\", "Show or hide the sidebar"),
        ("Ctrl Shift S", "Sync"),
        ("Ctrl Alt ← / →", "Back / forward"),
        ("Ctrl click", "Follow a link in the editor"),
        ("Ctrl + / Ctrl −", "Zoom"),
    ];
    egui::Grid::new("shortcuts").num_columns(2).spacing([28.0, 8.0]).show(ui, |ui| {
        for (k, what) in keys {
            ui.label(RichText::new(k).family(egui::FontFamily::Monospace).size(12.5).color(p.text));
            ui.label(RichText::new(what).color(p.muted));
            ui.end_row();
        }
    });
}

/// A clickable preview of a colour theme in the current light/dark mode.
fn theme_swatch(ui: &mut Ui, t: theme::ThemeName, selected: bool, dark: bool) -> egui::Response {
    let pal = t.palette(dark);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(124.0, 70.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = egui::CornerRadius::same(10);
        painter.rect_filled(rect, radius, pal.bg);
        // The sidebar colour down the left edge.
        let strip = egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + 18.0, rect.bottom()));
        painter.rect_filled(strip, egui::CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }, pal.panel);
        for (i, color) in [pal.accent, pal.red, pal.green, pal.blue, pal.purple].into_iter().enumerate() {
            painter.circle_filled(egui::pos2(rect.left() + 32.0 + i as f32 * 15.0, rect.top() + 22.0), 5.5, color);
        }
        painter.text(
            egui::pos2(rect.left() + 27.0, rect.bottom() - 18.0),
            egui::Align2::LEFT_CENTER,
            t.label(),
            egui::FontId::new(13.5, theme::semibold()),
            pal.text,
        );
        let stroke = if selected {
            egui::Stroke::new(2.0, theme::palette(ui.ctx()).accent)
        } else {
            egui::Stroke::new(1.0, pal.border)
        };
        painter.rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

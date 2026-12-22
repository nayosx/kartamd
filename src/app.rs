//! Application state and the actions that change it. The views live in their own
//! modules (`sidebar`, `editor`, `pages`, `search`, `dialogs`) as further `impl App` blocks.

use crate::git::{self, Git};
use crate::theme;
use crate::vault::{self, TrashItem, Vault};
use crate::{attach, editor, time};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const AUTOSAVE_DELAY: Duration = Duration::from_millis(800);
const TOAST_TIME: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Edit,
    Preview,
    Split,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeChoice {
    System,
    Light,
    Dark,
}

/// How a note opens.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenIn {
    /// Whatever view was used last.
    Last,
    Edit,
    Read,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Name,
    Recent,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RightTab {
    #[default]
    Links,
    Outline,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SidebarTab {
    #[default]
    Files,
    Tags,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum SettingsTab {
    #[default]
    General,
    UiMenus,
    Sync,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct NoteMenuItems {
    pub pin: bool,
    pub tags: bool,
    pub color: bool,
    pub rename: bool,
    pub duplicate: bool,
    pub move_to: bool,
    pub copy_to: bool,
    pub word_wrap: bool,
    pub attachments: bool,
    pub copy_markdown: bool,
    pub export_md: bool,
    pub export_txt: bool,
    pub copy_path: bool,
    pub copy_relative_path: bool,
    pub copy_wiki_link: bool,
    pub open_external: bool,
    pub reveal: bool,
    pub trash: bool,
}

impl Default for NoteMenuItems {
    fn default() -> Self {
        NoteMenuItems {
            pin: true,
            tags: true,
            color: true,
            rename: true,
            duplicate: true,
            move_to: true,
            copy_to: true,
            word_wrap: true,
            attachments: true,
            copy_markdown: true,
            export_md: false,
            export_txt: false,
            copy_path: true,
            copy_relative_path: true,
            copy_wiki_link: true,
            open_external: true,
            reveal: true,
            trash: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct FolderMenuItems {
    pub new_note: bool,
    pub new_folder: bool,
    pub rename: bool,
    pub move_to: bool,
    pub copy_path: bool,
    pub copy_relative_path: bool,
    pub reveal: bool,
    pub open_terminal: bool,
    pub trash: bool,
}

impl Default for FolderMenuItems {
    fn default() -> Self {
        FolderMenuItems {
            new_note: true,
            new_folder: true,
            rename: true,
            move_to: true,
            copy_path: true,
            copy_relative_path: true,
            reveal: true,
            open_terminal: true,
            trash: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct VaultMenuItems {
    pub copy_path: bool,
    pub reveal: bool,
    pub open_terminal: bool,
    pub reload: bool,
}

impl Default for VaultMenuItems {
    fn default() -> Self {
        VaultMenuItems { copy_path: true, reveal: true, open_terminal: true, reload: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct MenuConfig {
    pub note_context: NoteMenuItems,
    pub note_header: NoteMenuItems,
    pub folder_context: FolderMenuItems,
    pub vault_header: VaultMenuItems,
}

/// A vault in the repository switcher: a notes folder and the git remote it syncs with.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Repo {
    pub path: PathBuf,
    /// The folder's `origin` remote, as last seen (empty if none).
    pub url: String,
}

impl Repo {
    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(|| self.path.display().to_string(), |n| n.to_string_lossy().into_owned())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub vault: Option<PathBuf>,
    /// Vaults to switch between, each usually its own git repository.
    pub repos: Vec<Repo>,
    pub recent: Vec<PathBuf>,
    pub last_note: Option<String>,
    pub theme: ThemeChoice,
    /// Colour scheme (Gruvbox, Nord, ...); `theme` picks its light or dark variant.
    pub color_theme: theme::ThemeName,
    pub font_size: f32,
    pub view: View,
    pub open_in: OpenIn,
    pub show_sidebar: bool,
    pub show_links: bool,
    pub right_tab: RightTab,
    pub sidebar_tab: SidebarTab,
    pub daily_folder: String,
    pub word_wrap: bool,
    pub readable_width: bool,
    pub render_mermaid: bool,
    pub keep_in_dock: bool,
    pub show_tabs: bool,
    pub preview_tabs: bool,
    pub tabs_by_vault: std::collections::BTreeMap<String, Vec<String>>,
    pub menus: MenuConfig,
    pub sort: Sort,
    /// Folders open in the sidebar tree.
    pub expanded: BTreeSet<String>,
    pub auto_sync_minutes: u32,
    pub sync_on_open: bool,
    pub sync_on_close: bool,
    /// Look for a new release when KartaMD starts.
    pub check_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            vault: None,
            repos: Vec::new(),
            recent: Vec::new(),
            last_note: None,
            theme: ThemeChoice::System,
            color_theme: theme::ThemeName::Gruvbox,
            font_size: 16.0,
            view: View::Edit,
            open_in: OpenIn::Last,
            show_sidebar: true,
            show_links: false,
            right_tab: RightTab::Links,
            sidebar_tab: SidebarTab::Files,
            daily_folder: "Daily".to_string(),
            word_wrap: true,
            readable_width: true,
            render_mermaid: true,
            keep_in_dock: true,
            show_tabs: true,
            preview_tabs: true,
            tabs_by_vault: std::collections::BTreeMap::new(),
            menus: MenuConfig::default(),
            sort: Sort::Name,
            expanded: BTreeSet::new(),
            auto_sync_minutes: 10,
            sync_on_open: true,
            sync_on_close: true,
            check_updates: true,
        }
    }
}

pub(crate) struct OpenNote {
    pub rel: String,
    pub text: String,
    pub saved: String,
    /// The file used CRLF line endings; they are restored on save.
    pub crlf: bool,
    pub edited: Option<Instant>,
}

/// What the main area shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Page {
    Notes,
    Trash,
    Settings,
}

pub(crate) enum Dialog {
    /// `checklist`: start the note with a numbered checklist.
    NewNote { folder: String, name: String, checklist: bool },
    NewFolder { parent: String, name: String },
    Rename { rel: String, name: String },
    Delete { rel: String },
    /// Picks a folder to move `rel` to, or with `copy`, to put a copy in.
    Move { rel: String, copy: bool },
    /// The note's tags, comma-separated.
    Tags { rel: String, text: String },
    Remote { url: String },
    Clone { url: String, parent: Option<PathBuf> },
    EmptyTrash,
    DeleteForever { name: String },
}

#[derive(Clone, Debug)]
pub(crate) enum Action {
    Open(String),
    OpenPreview(String),
    OpenPermanent(String),
    KeepTab(String),
    Link(String),
    NewNote(String),
    NewFolder(String),
    Rename(String),
    Delete(String),
    Move(String),
    MoveTo(String, String),
    Restore(String),
    DeleteForever(String),
    EmptyTrash,
    Save,
    Sync,
    Rescan,
    OpenVault,
    CloneVault,
    SwitchRepo(PathBuf),
    CheckUpdates,
    InstallUpdate,
    /// Quits and starts the freshly installed version.
    RestartForUpdate,
    /// Drops a vault from the switcher; its files stay on disk.
    RemoveRepo(PathBuf),
    Back,
    Forward,
    Search,
    Page(Page),
    OpenMenuSettings,
    SetView(View),
    ToggleView,
    Format(editor::Op),
    /// Add images to the open note; None asks with a file dialog.
    AddImages(Option<Vec<PathBuf>>),
    /// Attach files of any kind to the open note as links (images are shown); None asks.
    AttachFiles(Option<Vec<PathBuf>>),
    CopyTo(String),
    Duplicate(String),
    TogglePin(String),
    /// A note's background colour (a name from `scrap_core::colors::NAMES`), or none.
    SetColor(String, Option<&'static str>),
    EditTags(String),
    /// Saves a note to a file chosen by the user: markdown, or plain text (`true`).
    Export(String, bool),
    /// Opens search with this query (a `#tag`, say).
    SearchFor(String),
    CopyNote,
    CopyPath(String),
    CopyRelativePath(String),
    CopyWikiLink(String),
    Reveal(String),
    OpenExternal(String),
    OpenTerminal(String),
    ToggleFolder(String),
    Find,
    FindReplace,
    ReplaceOne,
    ReplaceAll,
    JumpToHeading(usize, usize),
    DailyNote,
    ToggleWordWrap,
    CollapseAllFolders,
    ExpandAllFolders,
    ZoomMermaid(String, std::sync::Arc<[u8]>),
    ZoomImage(String, String),
    CloseTab(String),
    CloseOtherTabs(String),
    CloseAllTabs,
    NextTab,
    PrevTab,
    SwitchTab(usize),
    MoveTabLeft,
    MoveTabRight,
    ReopenClosedTab,
    /// Opens the visual tab switcher modal: `(reverse, hold_ctrl)`.
    OpenTabSwitcher(bool, bool),
}

pub(crate) struct Toast {
    pub text: String,
    pub err: bool,
    pub at: Instant,
    /// A button on the toast, such as "Undo".
    pub action: Option<(String, Action)>,
}

#[derive(Default)]
pub(crate) struct SearchState {
    pub query: String,
    pub selected: usize,
}

pub(crate) struct TabSwitcher {
    pub items: Vec<String>,
    pub selected: usize,
    pub hold_ctrl: bool,
}

#[derive(Default)]
pub(crate) struct FindState {
    pub query: String,
    pub replace: String,
    pub replace_open: bool,
    pub focus_replace: bool,
    pub current: usize,
    pub focus: bool,
    pub jump: bool,
    /// Match count observed in Read view on the previous frame (when view == Preview).
    pub read_count: usize,
}

pub(crate) enum ZoomSource {
    Bytes { uri: String, bytes: std::sync::Arc<[u8]> },
    Uri(String),
}

pub(crate) struct ImageZoom {
    pub title: String,
    pub source: ZoomSource,
    pub scale: f32,
    pub pan: egui::Vec2,
    pub natural_size: Option<egui::Vec2>,
    pub fit_next: bool,
    pub bytes_registered: bool,
    pub raster_scale: Option<f32>,
}

pub struct App {
    pub(crate) ctx: egui::Context,
    pub(crate) s: Settings,
    pub(crate) vault: Option<Vault>,
    pub(crate) note: Option<OpenNote>,
    pub(crate) page: Page,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) history: Vec<String>,
    pub(crate) hist_pos: usize,
    pub(crate) tabs: Vec<String>,
    pub(crate) preview_tab: Option<String>,
    pub(crate) tab_mru: Vec<String>,
    pub(crate) closed_tabs: Vec<String>,
    pub(crate) tab_switcher: Option<TabSwitcher>,
    pub(crate) tab_scroll_x: f32,
    pub(crate) tab_scroll_max_x: f32,
    pub(crate) tab_scroll_target_x: Option<f32>,
    pub(crate) scroll_active_tab: bool,
    pub(crate) search: Option<SearchState>,
    pub(crate) find: Option<FindState>,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) git: Git,
    pub(crate) last_sync: Instant,
    /// When the last sync finished successfully (Unix millis).
    pub(crate) synced_at: Option<u64>,
    pub(crate) unsynced: bool,
    sync_after_status: bool,
    pub(crate) toasts: Vec<Toast>,
    focused: bool,
    pub(crate) focus_editor: bool,
    /// Whether egui saw the V key go down; see `handle_paste`.
    v_down: bool,
    title: String,
    pub(crate) actions: Vec<Action>,
    /// Phone-sized window: the file list replaces the note instead of sitting beside it.
    pub(crate) narrow: bool,
    pub(crate) trash: Vec<TrashItem>,
    pub(crate) backlinks: Vec<usize>,
    pub(crate) backlinks_key: (String, u64),
    pub(crate) expanded_tags: BTreeSet<String>,
    pub(crate) jump_heading: Option<(usize, usize)>,
    pub(crate) complete_selected: usize,
    pub(crate) complete_dismissed: Option<usize>,
    pub(crate) split_scroll: (f32, f32),
    pub(crate) split_max: (f32, f32),
    pub(crate) split_sync_target: Option<(bool, f32)>,
    pub(crate) image_zoom: Option<ImageZoom>,
    pub(crate) dev: Option<crate::dev::Dev>,
    pub(crate) updater: crate::update::Updater,
    /// Set when an update is installed: started once this instance has saved and exited.
    pub(crate) restart: Option<crate::update::Restart>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, vault: Option<PathBuf>) -> Self {
        let s: Settings = cc.storage.and_then(|st| eframe::get_value(st, eframe::APP_KEY)).unwrap_or_default();
        theme::install(&cc.egui_ctx, s.color_theme);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut app = App {
            ctx: cc.egui_ctx.clone(),
            s,
            vault: None,
            note: None,
            page: Page::Notes,
            settings_tab: SettingsTab::General,
            history: Vec::new(),
            hist_pos: 0,
            tabs: Vec::new(),
            preview_tab: None,
            tab_mru: Vec::new(),
            closed_tabs: Vec::new(),
            tab_switcher: None,
            tab_scroll_x: 0.0,
            tab_scroll_max_x: 0.0,
            tab_scroll_target_x: None,
            scroll_active_tab: false,
            search: None,
            find: None,
            dialog: None,
            git: Git::new(),
            last_sync: Instant::now(),
            synced_at: None,
            unsynced: false,
            sync_after_status: false,
            toasts: Vec::new(),
            focused: true,
            focus_editor: false,
            v_down: false,
            title: String::new(),
            actions: Vec::new(),
            narrow: false,
            trash: Vec::new(),
            backlinks: Vec::new(),
            backlinks_key: (String::new(), 0),
            expanded_tags: BTreeSet::new(),
            jump_heading: None,
            complete_selected: 0,
            complete_dismissed: None,
            split_scroll: (0.0, 0.0),
            split_max: (0.0, 0.0),
            split_sync_target: None,
            image_zoom: None,
            dev: crate::dev::Dev::from_env(),
            updater: crate::update::Updater::new(),
            restart: None,
        };
        app.apply_theme();
        if let Some(path) = vault.or_else(|| app.s.vault.clone()) {
            app.open_vault(path);
        }
        if app.s.check_updates && app.dev.is_none() {
            app.updater.check(&app.ctx);
        }
        app
    }

    pub(crate) fn apply_theme(&self) {
        self.ctx.set_theme(match self.s.theme {
            ThemeChoice::System => egui::ThemePreference::System,
            ThemeChoice::Light => egui::ThemePreference::Light,
            ThemeChoice::Dark => egui::ThemePreference::Dark,
        });
    }

    // ---------------------------------------------------------------------
    // Messages
    // ---------------------------------------------------------------------

    pub(crate) fn info(&mut self, text: impl Into<String>) {
        self.toast(text, false, None);
    }

    pub(crate) fn error(&mut self, text: impl Into<String>) {
        self.toast(text, true, None);
    }

    pub(crate) fn toast(&mut self, text: impl Into<String>, err: bool, action: Option<(String, Action)>) {
        self.toasts.retain(|t| t.err);
        self.toasts.push(Toast { text: text.into(), err, at: Instant::now(), action });
        self.toasts.truncate(3);
    }

    // ---------------------------------------------------------------------
    // Vault and notes
    // ---------------------------------------------------------------------

    pub(crate) fn open_vault(&mut self, path: PathBuf) {
        self.save_now();
        match Vault::open(path.clone()) {
            Ok(v) => {
                self.vault = Some(v);
                self.note = None;
                self.page = Page::Notes;
                self.history.clear();
                self.hist_pos = 0;
                let vault_key = path.to_string_lossy().into_owned();
                self.tabs = self
                    .s
                    .tabs_by_vault
                    .get(&vault_key)
                    .map(|list| {
                        list.iter()
                            .filter(|rel| self.vault.as_ref().is_some_and(|v| v.index_of(rel).is_some()))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                self.tab_mru = self.tabs.clone();
                self.preview_tab = None;
                self.closed_tabs.clear();
                self.tab_switcher = None;
                self.tab_scroll_x = 0.0;
                self.tab_scroll_max_x = 0.0;
                self.tab_scroll_target_x = None;
                self.scroll_active_tab = true;
                self.s.recent.retain(|p| p != &path);
                self.s.recent.insert(0, path.clone());
                self.s.recent.truncate(8);
                if !self.s.repos.iter().any(|r| r.path == path) {
                    self.s.repos.push(Repo { path: path.clone(), url: String::new() });
                }
                if self.s.vault.as_ref() != Some(&path) {
                    self.s.expanded.clear();
                }
                self.s.vault = Some(path.clone());
                if let Some(f) = &mut self.find {
                    f.current = 0;
                    f.read_count = 0;
                    f.jump = !f.query.is_empty();
                }
                self.jump_heading = None;
                self.complete_selected = 0;
                self.complete_dismissed = None;
                self.split_scroll = (0.0, 0.0);
                self.split_max = (0.0, 0.0);
                self.split_sync_target = None;
                self.git.set_root(Some(path), &self.ctx);
                self.sync_after_status = self.s.sync_on_open;
                self.last_sync = Instant::now();
                self.synced_at = None;
                self.unsynced = false;
                if let Some(rel) = self.s.last_note.clone() {
                    if self.vault.as_ref().is_some_and(|v| v.index_of(&rel).is_some()) {
                        self.open(&rel, true);
                    }
                } else if let Some(first) = self.tabs.first().cloned() {
                    self.open(&first, true);
                }
                self.sync_saved_tabs();
            }
            Err(e) => {
                self.s.vault = None;
                self.error(format!("Could not open {}: {e}", path.display()));
            }
        }
    }

    pub(crate) fn open(&mut self, rel: &str, push: bool) {
        self.open_with_mode(rel, push, false);
    }

    pub(crate) fn open_with_mode(&mut self, rel: &str, push: bool, preview: bool) {
        self.save_now();
        let Some(v) = &self.vault else { return };
        match v.read(rel) {
            Ok(raw) => {
                let (text, crlf) = normalize(raw);
                let empty = text.trim().is_empty();
                self.note = Some(OpenNote { rel: rel.to_string(), saved: text.clone(), text, crlf, edited: None });
                self.page = Page::Notes;
                if push {
                    if !self.history.is_empty() {
                        self.history.truncate(self.hist_pos + 1);
                    }
                    if self.history.last().map(String::as_str) != Some(rel) {
                        self.history.push(rel.to_string());
                    }
                    self.hist_pos = self.history.len() - 1;
                }
                match self.s.open_in {
                    OpenIn::Last => {}
                    OpenIn::Edit => self.s.view = View::Edit,
                    OpenIn::Read => self.s.view = View::Preview,
                }
                // An empty note is for writing.
                if empty && self.s.view == View::Preview {
                    self.s.view = View::Edit;
                }
                self.reveal_in_tree(rel);
                self.s.last_note = Some(rel.to_string());
                let use_preview = preview && self.s.preview_tabs;
                if let Some(replaced) = open_tab(&mut self.tabs, &mut self.preview_tab, rel, use_preview) {
                    self.tab_mru.retain(|t| t != &replaced);
                }
                touch_mru(&mut self.tab_mru, rel);
                self.scroll_active_tab = true;
                self.sync_saved_tabs();
                if let Some(f) = &mut self.find {
                    f.current = 0;
                    f.read_count = 0;
                    f.jump = !f.query.is_empty();
                }
                self.jump_heading = None;
                self.complete_selected = 0;
                self.complete_dismissed = None;
                self.split_scroll = (0.0, 0.0);
                self.split_max = (0.0, 0.0);
                self.split_sync_target = None;
                self.focus_editor = true;
            }
            Err(e) => self.error(format!("Could not open {rel}: {e}")),
        }
    }

    /// Opens the folders above `rel` in the sidebar.
    fn reveal_in_tree(&mut self, rel: &str) {
        let mut folder = vault::parent(rel);
        while !folder.is_empty() {
            self.s.expanded.insert(folder.to_string());
            folder = vault::parent(folder);
        }
    }

    pub(crate) fn save_now(&mut self) {
        let (Some(v), Some(n)) = (self.vault.as_mut(), self.note.as_mut()) else { return };
        n.edited = None;
        if n.text == n.saved {
            return;
        }
        if self.preview_tab.as_deref() == Some(n.rel.as_str()) {
            self.preview_tab = None;
        }
        let out = if n.crlf { n.text.replace('\n', "\r\n") } else { n.text.clone() };
        match v.save(&n.rel, &out) {
            Ok(()) => {
                n.saved = n.text.clone();
                self.unsynced = true;
            }
            Err(e) => {
                let msg = format!("Could not save {}: {e}", n.rel);
                self.error(msg);
            }
        }
    }

    /// Picks up on-disk changes to the open note, unless it has unsaved edits.
    fn reload_current(&mut self) {
        let Some(v) = &self.vault else { return };
        let Some(n) = &mut self.note else { return };
        if n.text != n.saved {
            return;
        }
        match v.read(&n.rel) {
            Ok(raw) => {
                let (text, crlf) = normalize(raw);
                if text != n.saved {
                    n.text = text.clone();
                    n.saved = text;
                    n.crlf = crlf;
                }
            }
            Err(_) => self.note = None,
        }
    }

    pub(crate) fn rescan(&mut self) {
        self.save_now();
        if let Some(v) = &mut self.vault {
            v.rescan();
            self.tabs.retain(|t| v.index_of(t).is_some());
            self.tab_mru.retain(|t| v.index_of(t).is_some());
            self.closed_tabs.retain(|t| v.index_of(t).is_some());
            if self.preview_tab.as_ref().is_some_and(|p| !self.tabs.iter().any(|t| t == p)) {
                self.preview_tab = None;
            }
        }
        self.reload_current();
        if self.note.is_none() {
            if let Some(first) = self.tabs.first().cloned() {
                self.open(&first, false);
            }
        }
        self.sync_saved_tabs();
        self.refresh_trash();
    }

    fn sync_saved_tabs(&mut self) {
        if let Some(v) = &self.vault {
            let key = v.root.to_string_lossy().into_owned();
            if self.tabs.is_empty() {
                self.s.tabs_by_vault.remove(&key);
            } else {
                self.s.tabs_by_vault.insert(key, self.tabs.clone());
            }
        }
    }

    pub(crate) fn refresh_trash(&mut self) {
        self.trash = self.vault.as_ref().map(Vault::trash).unwrap_or_default();
    }

    /// Points everything that refers to `rel` (or something inside it) at `new_rel`.
    fn relocated(&mut self, rel: &str, new_rel: &str) {
        let prefix = format!("{rel}/");
        let fix = |p: &mut String| {
            if p == rel {
                *p = new_rel.to_string();
            } else if let Some(rest) = p.strip_prefix(&prefix).map(str::to_string) {
                *p = format!("{new_rel}/{rest}");
            }
        };
        if let Some(n) = &mut self.note {
            fix(&mut n.rel);
        }
        self.history.iter_mut().for_each(fix);
        relocate_tabs(&mut self.tabs, rel, new_rel);
        relocate_tabs(&mut self.tab_mru, rel, new_rel);
        relocate_tabs(&mut self.closed_tabs, rel, new_rel);
        if let Some(p) = &mut self.preview_tab {
            fix(p);
        }
        self.sync_saved_tabs();
        if let Some(last) = &mut self.s.last_note {
            fix(last);
        }
        let expanded: Vec<String> = std::mem::take(&mut self.s.expanded).into_iter().collect();
        for mut e in expanded {
            fix(&mut e);
            self.s.expanded.insert(e);
        }
        if let Some(n) = &self.note {
            let rel = n.rel.clone();
            self.reveal_in_tree(&rel);
        }
        // Links in the open note may have been rewritten.
        self.reload_current();
        self.unsynced = true;
    }

    // ---------------------------------------------------------------------
    // Sync
    // ---------------------------------------------------------------------

    pub(crate) fn sync(&mut self) {
        if !self.git.available {
            self.error("git is not installed or not on PATH");
            return;
        }
        if self.vault.is_none() || self.git.busy.is_some() {
            return;
        }
        match self.git.status.as_ref().map(|s| s.is_repo) {
            Some(true) => {
                self.save_now();
                self.git.sync(&self.ctx);
                self.last_sync = Instant::now();
                self.unsynced = false;
            }
            Some(false) => {
                self.page = Page::Settings;
                self.info("This vault isn't a git repository yet. Set it up under Sync.");
            }
            None => {}
        }
    }

    fn poll_git(&mut self) {
        for finished in self.git.poll() {
            let op = finished.op;
            match finished.result {
                Ok(path) if op == "clone" => {
                    self.open_vault(PathBuf::from(path));
                    self.info("Vault cloned");
                }
                Ok(msg) => {
                    if op == "sync" {
                        self.synced_at = Some(time::now_millis());
                    }
                    // Routine "nothing to do" syncs don't need a message.
                    if msg != "Already up to date" {
                        self.info(msg);
                    }
                }
                Err(e) => self.error(e),
            }
            if op != "clone" {
                self.rescan();
            }
        }
        // Keep the switcher's remote URL for this vault current.
        if let (Some(st), Some(v)) = (&self.git.status, &self.vault) {
            let url = st.remote.clone().unwrap_or_default();
            if let Some(repo) = self.s.repos.iter_mut().find(|r| r.path == v.root) {
                if repo.url != url {
                    repo.url = url;
                }
            }
        }
        if self.sync_after_status {
            if let Some(st) = &self.git.status {
                self.sync_after_status = false;
                if st.is_repo && st.remote.is_some() {
                    self.sync();
                }
            }
        }
    }

    // ---------------------------------------------------------------------
    // Links
    // ---------------------------------------------------------------------

    fn follow_link(&mut self, url: &str) {
        // A checkbox clicked in Read view: tick or untick that item.
        if let Some(nth) = url.strip_prefix("task:").and_then(|n| n.parse().ok()) {
            if let Some(n) = &mut self.note {
                if let Some(text) = scrap_core::lists::toggle_task(&n.text, nth) {
                    n.text = text;
                    self.save_now();
                }
            }
            return;
        }
        if let Some(target) = url.strip_prefix("wiki:") {
            self.open_wiki(target);
            return;
        }
        if url.contains("://") || url.starts_with("mailto:") {
            self.ctx.open_url(egui::OpenUrl::new_tab(url));
            return;
        }
        // A link to a file in the vault that isn't a note (an attachment): open it.
        if let (Some(v), Some(n)) = (&self.vault, &self.note) {
            if let Some(file) = scrap_core::attachments::resolve(&n.rel, url).map(|r| v.path(&r)) {
                if file.is_file() && file.extension().is_none_or(|e| e != "md") {
                    if let Err(e) = crate::reveal::open_file(&file) {
                        self.error(format!("Couldn't open {}: {e}", file.display()));
                    }
                    return;
                }
            }
        }
        let decoded = url.replace("%20", " ");
        let path = decoded.split('#').next().unwrap_or("").trim_start_matches("./");
        if path.is_empty() {
            return;
        }
        let folder = self.current_folder();
        let joined = vault::join(&folder, path);
        let found = self
            .vault
            .as_ref()
            .and_then(|v| v.index_of(&joined).or_else(|| v.index_of(path)).map(|i| v.notes[i].rel.clone()));
        match found {
            Some(rel) => self.open_with_mode(&rel, true, true),
            None => self.open_wiki(path),
        }
    }

    /// Opens the note a wiki link points to, creating it if it doesn't exist yet.
    fn open_wiki(&mut self, target: &str) {
        let Some(v) = &mut self.vault else { return };
        if let Some(i) = v.resolve(target) {
            let rel = v.notes[i].rel.clone();
            self.open_with_mode(&rel, true, true);
            return;
        }
        let name = target.split('#').next().unwrap_or("").trim();
        let name = name.strip_suffix(".md").unwrap_or(name);
        if name.is_empty() {
            return;
        }
        let (folder, name) = name.rsplit_once('/').unwrap_or(("", name));
        match v.create_note(folder, name) {
            Ok(rel) => {
                self.unsynced = true;
                self.open(&rel, true);
            }
            Err(e) => self.error(format!("Could not create note: {e}")),
        }
    }

    pub(crate) fn current_folder(&self) -> String {
        self.note.as_ref().map(|n| vault::parent(&n.rel).to_string()).unwrap_or_default()
    }

    // ---------------------------------------------------------------------
    // Actions
    // ---------------------------------------------------------------------

    fn process_actions(&mut self) {
        for action in std::mem::take(&mut self.actions) {
            self.run(action);
        }
    }

    pub(crate) fn run(&mut self, action: Action) {
        match action {
            Action::Open(rel) => {
                self.open(&rel, true);
                if self.narrow {
                    self.s.show_sidebar = false;
                }
            }
            Action::OpenPreview(rel) => {
                if !(self.note.as_ref().is_some_and(|n| n.rel == rel) && self.page == Page::Notes) {
                    self.open_with_mode(&rel, true, true);
                }
                if self.narrow {
                    self.s.show_sidebar = false;
                }
            }
            Action::OpenPermanent(rel) => {
                if self.note.as_ref().is_some_and(|n| n.rel == rel) {
                    self.page = Page::Notes;
                    if self.preview_tab.as_deref() == Some(rel.as_str()) {
                        self.preview_tab = None;
                    }
                } else {
                    self.open_with_mode(&rel, true, false);
                }
                if self.narrow {
                    self.s.show_sidebar = false;
                }
            }
            Action::KeepTab(rel) => {
                if self.preview_tab.as_deref() == Some(rel.as_str()) {
                    self.preview_tab = None;
                }
            }
            Action::Link(url) => self.follow_link(&url),
            Action::NewNote(folder) => {
                self.dialog = Some(Dialog::NewNote { folder, name: String::new(), checklist: false })
            }
            Action::NewFolder(parent) => self.dialog = Some(Dialog::NewFolder { parent, name: String::new() }),
            Action::Rename(rel) => {
                let name = vault::stem(&rel);
                self.dialog = Some(Dialog::Rename { rel, name });
            }
            Action::Delete(rel) => self.dialog = Some(Dialog::Delete { rel }),
            Action::Move(rel) => self.dialog = Some(Dialog::Move { rel, copy: false }),
            Action::CopyTo(rel) => self.dialog = Some(Dialog::Move { rel, copy: true }),
            Action::Duplicate(rel) => {
                self.save_now();
                let Some(v) = &mut self.vault else { return };
                match v.duplicate(&rel) {
                    Ok(new_rel) => {
                        self.unsynced = true;
                        self.open(&new_rel, true);
                        self.info(format!("Duplicated as {}", vault::stem(&new_rel)));
                    }
                    Err(e) => self.error(format!("Could not duplicate: {e}")),
                }
            }
            Action::TogglePin(rel) => {
                let pinned = self.note_text(&rel).is_some_and(|t| scrap_core::meta::pinned(&t));
                self.update_note(&rel, |t| scrap_core::meta::set_pinned(t, !pinned));
                self.info(if pinned { "Unpinned" } else { "Pinned to the top" });
            }
            Action::SetColor(rel, color) => self.update_note(&rel, |t| scrap_core::meta::set_color(t, color)),
            Action::EditTags(rel) => {
                let tags = self.note_text(&rel).map(|t| scrap_core::meta::front_tags(&t)).unwrap_or_default();
                self.dialog = Some(Dialog::Tags { rel, text: tags.join(", ") });
            }
            Action::Export(rel, txt) => self.export(&rel, txt),
            Action::SearchFor(query) => {
                self.search = Some(SearchState { query, selected: 0 });
            }
            Action::AttachFiles(paths) => {
                let paths = paths.or_else(|| rfd::FileDialog::new().set_title("Attach files").pick_files());
                if let Some(paths) = paths {
                    self.attach_files(&paths);
                }
            }
            Action::MoveTo(rel, folder) => self.move_to(&rel, &folder),
            Action::Restore(name) => {
                let Some(v) = &mut self.vault else { return };
                match v.restore(&name) {
                    Ok(rel) => {
                        self.unsynced = true;
                        let to = vault::parent(&rel);
                        self.info(format!("Restored to {}", if to.is_empty() { "Notes" } else { to }));
                        self.refresh_trash();
                        if v_is_note(&rel) {
                            self.reveal_in_tree(&rel);
                        }
                    }
                    Err(e) => self.error(format!("Could not restore: {e}")),
                }
            }
            Action::DeleteForever(name) => self.dialog = Some(Dialog::DeleteForever { name }),
            Action::EmptyTrash => self.dialog = Some(Dialog::EmptyTrash),
            Action::Save => {
                self.save_now();
                self.info("Saved");
            }
            Action::Sync => self.sync(),
            Action::CheckUpdates => self.updater.check(&self.ctx),
            Action::InstallUpdate => {
                self.save_now();
                self.updater.install(&self.ctx);
            }
            Action::RestartForUpdate => {
                if let crate::update::State::Ready(restart) = &self.updater.state {
                    self.restart = Some(restart.clone());
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Action::Rescan => self.rescan(),
            Action::OpenVault => {
                if let Some(path) = rfd::FileDialog::new().set_title("Open folder as vault").pick_folder() {
                    self.open_vault(path);
                }
            }
            Action::CloneVault => self.dialog = Some(Dialog::Clone { url: String::new(), parent: None }),
            Action::SwitchRepo(path) => self.switch_repo(path),
            Action::RemoveRepo(path) => self.s.repos.retain(|r| r.path != path),
            Action::Back => {
                if self.hist_pos > 0 {
                    self.hist_pos -= 1;
                    let rel = self.history[self.hist_pos].clone();
                    self.open(&rel, false);
                }
            }
            Action::Forward => {
                if self.hist_pos + 1 < self.history.len() {
                    self.hist_pos += 1;
                    let rel = self.history[self.hist_pos].clone();
                    self.open(&rel, false);
                }
            }
            Action::Search => {
                if self.vault.is_some() {
                    self.search = Some(SearchState::default());
                }
            }
            Action::Page(page) => {
                self.save_now();
                self.page = page;
                if page == Page::Trash {
                    self.refresh_trash();
                }
                if self.narrow {
                    self.s.show_sidebar = false;
                }
            }
            Action::OpenMenuSettings => {
                self.save_now();
                self.page = Page::Settings;
                self.settings_tab = SettingsTab::UiMenus;
                if self.narrow {
                    self.s.show_sidebar = false;
                }
            }
            Action::SetView(view) => {
                self.s.view = view;
                self.focus_editor = view != View::Preview;
            }
            Action::ToggleView => {
                let view = if self.s.view == View::Preview { View::Edit } else { View::Preview };
                self.run(Action::SetView(view));
            }
            Action::Format(op) => self.format(op),
            Action::AddImages(paths) => {
                let paths = paths.or_else(|| {
                    rfd::FileDialog::new()
                        .set_title("Add images")
                        .add_filter("Images", &attach::EXTENSIONS)
                        .pick_files()
                });
                if let Some(paths) = paths {
                    self.add_images(&paths);
                }
            }
            Action::CopyNote => {
                if let Some(n) = &self.note {
                    // Plain markdown: colours are HTML that most apps would show as tags.
                    self.ctx.copy_text(scrap_core::colors::strip(&n.text));
                    self.info("Copied the note as markdown");
                }
            }
            Action::CopyPath(rel) => {
                if let Some(v) = &self.vault {
                    self.ctx.copy_text(format_path(&v.root, &rel, false));
                    self.info("Copied path");
                }
            }
            Action::CopyRelativePath(rel) => {
                if let Some(v) = &self.vault {
                    self.ctx.copy_text(format_path(&v.root, &rel, true));
                    self.info("Copied relative path");
                }
            }
            Action::CopyWikiLink(rel) => {
                if let Some(v) = &self.vault {
                    self.ctx.copy_text(wiki_link_for(v, &rel));
                    self.info("Copied wiki link");
                }
            }
            Action::Reveal(rel) => {
                if let Some(v) = &self.vault {
                    // In Explorer/Finder/the file manager, never the browser.
                    if let Err(e) = crate::reveal::reveal(&v.path(&rel)) {
                        self.error(format!("Couldn't open the file manager: {e}"));
                    }
                }
            }
            Action::OpenExternal(rel) => {
                if let Some(v) = &self.vault {
                    if let Err(e) = crate::reveal::open_file(&v.path(&rel)) {
                        self.error(format!("Couldn't open the file: {e}"));
                    }
                }
            }
            Action::OpenTerminal(rel) => {
                if let Some(v) = &self.vault {
                    let target = if rel.is_empty() { v.root.clone() } else { v.path(&rel) };
                    if let Err(e) = crate::reveal::open_terminal(&target) {
                        self.error(format!("Couldn't open terminal: {e}"));
                    }
                }
            }
            Action::ToggleFolder(rel) => {
                if !self.s.expanded.remove(&rel) {
                    self.s.expanded.insert(rel);
                }
            }
            Action::Find => {
                if self.note.is_some() && self.page == Page::Notes {
                    let f = self.find.get_or_insert_with(FindState::default);
                    f.focus = true;
                    f.jump = true;
                }
            }
            Action::FindReplace => {
                if self.note.is_some() && self.page == Page::Notes {
                    if self.s.view == View::Preview {
                        self.s.view = View::Edit;
                    }
                    let f = self.find.get_or_insert_with(FindState::default);
                    f.replace_open = true;
                    if f.query.is_empty() {
                        f.focus = true;
                    } else {
                        f.focus_replace = true;
                    }
                    f.jump = true;
                }
            }
            Action::ReplaceOne => self.replace_one(),
            Action::ReplaceAll => self.replace_all(),
            Action::JumpToHeading(byte_offset, idx) => {
                self.jump_heading = Some((byte_offset, idx));
            }
            Action::DailyNote => self.open_daily_note(),
            Action::ToggleWordWrap => self.s.word_wrap = !self.s.word_wrap,
            Action::CollapseAllFolders => self.s.expanded.clear(),
            Action::ExpandAllFolders => {
                if let Some(v) = &self.vault {
                    collect_dirs(&v.tree, &mut self.s.expanded);
                }
            }
            Action::ZoomMermaid(uri, bytes) => {
                self.image_zoom = Some(ImageZoom {
                    title: "Mermaid diagram".into(),
                    source: ZoomSource::Bytes { uri, bytes },
                    scale: 1.0,
                    pan: egui::Vec2::ZERO,
                    natural_size: None,
                    fit_next: true,
                    bytes_registered: false,
                    raster_scale: None,
                });
            }
            Action::ZoomImage(title, uri) => {
                self.image_zoom = Some(ImageZoom {
                    title,
                    source: ZoomSource::Uri(uri),
                    scale: 1.0,
                    pan: egui::Vec2::ZERO,
                    natural_size: None,
                    fit_next: true,
                    bytes_registered: false,
                    raster_scale: None,
                });
            }
            Action::CloseTab(rel) => {
                let is_active = self.note.as_ref().is_some_and(|n| n.rel == rel);
                if is_active {
                    self.save_now();
                }
                let active_rel = self.note.as_ref().map(|n| n.rel.clone());
                let existed = self.tabs.iter().any(|t| t == &rel);
                if existed {
                    push_closed_tab(&mut self.closed_tabs, &rel);
                    self.tab_mru.retain(|t| t != &rel);
                }
                if self.preview_tab.as_deref() == Some(rel.as_str()) {
                    self.preview_tab = None;
                }
                if let Some(next) = remove_tab(&mut self.tabs, &rel, active_rel.as_deref()) {
                    match next {
                        Some(next_rel) => self.open(&next_rel, false),
                        None => {
                            self.note = None;
                            self.s.last_note = None;
                        }
                    }
                }
                self.sync_saved_tabs();
            }
            Action::CloseOtherTabs(rel) => {
                self.save_now();
                for t in self.tabs.iter().filter(|t| *t != &rel).cloned().collect::<Vec<_>>() {
                    push_closed_tab(&mut self.closed_tabs, &t);
                }
                self.tabs.retain(|t| t == &rel);
                self.tab_mru.retain(|t| t == &rel);
                if self.preview_tab.as_deref() != Some(rel.as_str()) {
                    self.preview_tab = None;
                }
                if self.note.as_ref().map(|n| n.rel.as_str()) != Some(rel.as_str()) {
                    self.open(&rel, false);
                }
                self.sync_saved_tabs();
            }
            Action::CloseAllTabs => {
                self.save_now();
                for t in std::mem::take(&mut self.tabs) {
                    push_closed_tab(&mut self.closed_tabs, &t);
                }
                self.tab_mru.clear();
                self.preview_tab = None;
                self.note = None;
                self.s.last_note = None;
                self.sync_saved_tabs();
            }
            Action::NextTab => {
                if self.s.show_tabs && self.tabs.len() > 1 {
                    let idx = self
                        .note
                        .as_ref()
                        .and_then(|n| self.tabs.iter().position(|t| t == &n.rel))
                        .unwrap_or(0);
                    let next = self.tabs[(idx + 1) % self.tabs.len()].clone();
                    self.open(&next, false);
                }
            }
            Action::PrevTab => {
                if self.s.show_tabs && self.tabs.len() > 1 {
                    let len = self.tabs.len();
                    let idx = self
                        .note
                        .as_ref()
                        .and_then(|n| self.tabs.iter().position(|t| t == &n.rel))
                        .unwrap_or(0);
                    let prev = self.tabs[(idx + len - 1) % len].clone();
                    self.open(&prev, false);
                }
            }
            Action::SwitchTab(idx) => {
                if self.s.show_tabs {
                    if let Some(rel) = self.tabs.get(idx).cloned() {
                        self.open(&rel, false);
                    }
                }
            }
            Action::MoveTabLeft => {
                if self.s.show_tabs {
                    if let Some(rel) = self.note.as_ref().map(|n| n.rel.clone()) {
                        if move_tab(&mut self.tabs, &rel, -1) {
                            self.scroll_active_tab = true;
                            self.sync_saved_tabs();
                        }
                    }
                }
            }
            Action::MoveTabRight => {
                if self.s.show_tabs {
                    if let Some(rel) = self.note.as_ref().map(|n| n.rel.clone()) {
                        if move_tab(&mut self.tabs, &rel, 1) {
                            self.scroll_active_tab = true;
                            self.sync_saved_tabs();
                        }
                    }
                }
            }
            Action::ReopenClosedTab => {
                if self.s.show_tabs {
                    let mut target = None;
                    while let Some(rel) = self.closed_tabs.pop() {
                        let exists = self.vault.as_ref().is_some_and(|v| v.index_of(&rel).is_some());
                        if exists && !self.tabs.iter().any(|t| t == &rel) {
                            target = Some(rel);
                            break;
                        }
                    }
                    if let Some(rel) = target {
                        self.open(&rel, true);
                    }
                }
            }
            Action::OpenTabSwitcher(reverse, hold_ctrl) => {
                if self.s.show_tabs && !self.tabs.is_empty() {
                    if let Some(sw) = &mut self.tab_switcher {
                        if !sw.items.is_empty() {
                            let len = sw.items.len();
                            sw.selected = if reverse { (sw.selected + len - 1) % len } else { (sw.selected + 1) % len };
                        }
                    } else {
                        let items = ordered_mru_tabs(&self.tabs, &self.tab_mru);
                        let selected = if items.len() <= 1 {
                            0
                        } else if reverse {
                            items.len() - 1
                        } else {
                            1
                        };
                        self.tab_switcher = Some(TabSwitcher { items, selected, hold_ctrl });
                    }
                }
            }
        }
    }

    fn move_to(&mut self, rel: &str, folder: &str) {
        self.save_now();
        let Some(v) = &mut self.vault else { return };
        match v.move_to(rel, folder) {
            Ok(new_rel) if new_rel != rel => {
                self.relocated(rel, &new_rel);
                if !folder.is_empty() {
                    self.s.expanded.insert(folder.to_string());
                }
                let name = vault::stem(rel);
                let to = if folder.is_empty() { "Notes".to_string() } else { vault::stem(folder) };
                self.info(format!("Moved {name} to {to}"));
            }
            Ok(_) => {}
            Err(e) => self.error(format!("Could not move: {e}")),
        }
    }

    /// A note's current text: the editor's for the open note, else the file's.
    pub(crate) fn note_text(&self, rel: &str) -> Option<String> {
        match &self.note {
            Some(n) if n.rel == rel => Some(n.text.clone()),
            _ => self.vault.as_ref()?.read(rel).ok(),
        }
    }

    /// Changes a note's text with `change` (its properties, say) and saves it.
    pub(crate) fn update_note(&mut self, rel: &str, change: impl Fn(&str) -> String) {
        if let Some(n) = self.note.as_mut().filter(|n| n.rel == rel) {
            n.text = change(&n.text);
            self.save_now();
            return;
        }
        let Some(v) = &mut self.vault else { return };
        let result = v.read(rel).and_then(|text| v.save(rel, &change(&text)));
        match result {
            Ok(()) => self.unsynced = true,
            Err(e) => self.error(format!("Could not change the note: {e}")),
        }
    }

    /// Saves a note as a markdown file (colour tags removed, so it's plain markdown) or as
    /// plain text, wherever the user picks.
    fn export(&mut self, rel: &str, txt: bool) {
        let Some(text) = self.note_text(rel) else { return };
        let (ext, label) = if txt { ("txt", "Text") } else { ("md", "Markdown") };
        let Some(path) = rfd::FileDialog::new()
            .set_title(if txt { "Export as text" } else { "Export as markdown" })
            .set_file_name(format!("{}.{ext}", vault::stem(rel)))
            .add_filter(label, &[ext])
            .save_file()
        else {
            return;
        };
        let out = if txt { scrap_core::meta::plain_text(&text) } else { scrap_core::colors::strip(&text) };
        match std::fs::write(&path, out) {
            Ok(()) => self.info(format!("Exported to {}", path.display())),
            Err(e) => self.error(format!("Could not export: {e}")),
        }
    }

    /// Copies files into the vault's attachments and links them at the cursor: images are
    /// shown in the note, anything else becomes a link that opens it.
    fn attach_files(&mut self, paths: &[PathBuf]) {
        let (images, others): (Vec<PathBuf>, Vec<PathBuf>) = paths.iter().cloned().partition(|p| attach::is_image(p));
        if !images.is_empty() {
            self.add_images(&images);
        }
        if others.is_empty() {
            return;
        }
        let (Some(v), Some(n)) = (&self.vault, &self.note) else {
            self.error("Open a note to attach files to it");
            return;
        };
        let (root, rel) = (v.root.clone(), n.rel.clone());
        let mut links = Vec::new();
        for path in &others {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let copied = scrap_core::attachments::free_path_for(&root, &name)
                .and_then(|to| std::fs::copy(path, root.join(&to)).map(|_| to));
            match copied {
                Ok(to) => links.push(scrap_core::attachments::file_link(&rel, &to)),
                Err(e) => self.error(format!("Couldn't attach {}: {e}", path.display())),
            }
        }
        if links.is_empty() {
            return;
        }
        if self.s.view == View::Preview {
            self.s.view = View::Edit;
        }
        self.insert_block(&links.join("\n\n"));
        self.save_now();
        self.unsynced = true;
        let n = links.len();
        self.info(if n == 1 { "Attached a file".to_string() } else { format!("Attached {n} files") });
    }

    fn add_images(&mut self, paths: &[PathBuf]) {
        let (Some(v), Some(n)) = (&self.vault, &self.note) else {
            self.error("Open a note to add images to it");
            return;
        };
        let root = v.root.clone();
        let rel = n.rel.clone();
        let mut saved = Vec::new();
        for path in paths {
            if !attach::is_image(path) {
                self.error(format!("{} isn't an image", path.display()));
                continue;
            }
            match attach::import(&root, path) {
                Ok(s) => saved.push(s),
                Err(e) => self.error(e),
            }
        }
        self.insert_images(&rel, &saved);
    }

    /// Pastes the clipboard's image into the open note, if it holds one.
    fn paste_image(&mut self) {
        let (Some(v), Some(n)) = (&self.vault, &self.note) else { return };
        let (root, rel) = (v.root.clone(), n.rel.clone());
        match attach::import_clipboard(&root) {
            Ok(Some(saved)) => self.insert_images(&rel, &[saved]),
            Ok(None) => {}
            Err(e) => self.error(e),
        }
    }

    /// Links images just saved into the vault at the cursor of the note `rel`.
    fn insert_images(&mut self, rel: &str, saved: &[String]) {
        let markdown: Vec<String> =
            saved.iter().map(|s| format!("![]({})", scrap_core::attachments::link_from(rel, s))).collect();
        if markdown.is_empty() {
            return;
        }
        if self.s.view == View::Preview {
            self.s.view = View::Edit;
        }
        self.insert_block(&markdown.join("\n\n"));
        self.save_now();
        let n = markdown.len();
        self.info(if n == 1 { "Added image".to_string() } else { format!("Added {n} images") });
    }

    pub(crate) fn submit(&mut self, dialog: Dialog) {
        match dialog {
            Dialog::NewNote { folder, name, checklist } => {
                let Some(v) = &mut self.vault else { return };
                let created = v.create_note(&folder, &name).and_then(|rel| {
                    if checklist {
                        v.save(&rel, scrap_core::lists::NEW_CHECKLIST)?;
                    }
                    Ok(rel)
                });
                match created {
                    Ok(rel) => {
                        self.unsynced = true;
                        self.s.view = View::Edit;
                        self.open(&rel, true);
                        if checklist {
                            // Ready to type the first item.
                            self.s.view = View::Edit;
                            self.cursor_to_end();
                        }
                    }
                    Err(e) => self.error(format!("Could not create note: {e}")),
                }
            }
            Dialog::NewFolder { parent, name } => {
                let Some(v) = &mut self.vault else { return };
                match v.create_folder(&parent, &name) {
                    Ok(rel) => {
                        self.unsynced = true;
                        if !parent.is_empty() {
                            self.s.expanded.insert(parent);
                        }
                        self.s.expanded.insert(rel);
                    }
                    Err(e) => self.error(format!("Could not create folder: {e}")),
                }
            }
            Dialog::Rename { rel, name } => {
                self.save_now();
                let Some(v) = &mut self.vault else { return };
                match v.rename(&rel, &name) {
                    Ok(new_rel) => self.relocated(&rel, &new_rel),
                    Err(e) => self.error(format!("Could not rename: {e}")),
                }
            }
            Dialog::Delete { rel } => {
                let prefix = format!("{rel}/");
                let was_open = self.note.as_ref().is_some_and(|n| n.rel == rel || n.rel.starts_with(&prefix));
                if was_open {
                    self.save_now();
                    self.note = None;
                }
                self.tabs.retain(|t| t != &rel && !t.starts_with(&prefix));
                self.tab_mru.retain(|t| t != &rel && !t.starts_with(&prefix));
                self.closed_tabs.retain(|t| t != &rel && !t.starts_with(&prefix));
                if self.preview_tab.as_ref().is_some_and(|t| t == &rel || t.starts_with(&prefix)) {
                    self.preview_tab = None;
                }
                let Some(v) = &mut self.vault else { return };
                match v.delete(&rel) {
                    Ok(()) => {
                        self.unsynced = true;
                        self.history.retain(|p| *p != rel && !p.starts_with(&prefix));
                        self.hist_pos = self.history.len().saturating_sub(1);
                        if was_open {
                            if let Some(next) = self.tabs.first().cloned() {
                                self.open(&next, false);
                            } else {
                                self.s.last_note = None;
                            }
                        }
                        self.sync_saved_tabs();
                        self.refresh_trash();
                        // The newest trash entry from this path is the one just deleted.
                        let undo = self
                            .trash
                            .iter()
                            .filter(|t| t.original == rel)
                            .max_by_key(|t| t.deleted)
                            .map(|t| ("Undo".to_string(), Action::Restore(t.name.clone())));
                        self.toast(format!("Moved {} to the trash", vault::stem(&rel)), false, undo);
                    }
                    Err(e) => self.error(format!("Could not delete: {e}")),
                }
            }
            Dialog::Move { .. } => {}
            Dialog::Tags { rel, text } => {
                let tags: Vec<String> = text.split([',', ' ']).map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect();
                self.update_note(&rel, |t| scrap_core::meta::set_tags(t, &tags));
            }
            Dialog::Remote { url } => {
                let url = url.trim().to_string();
                if !url.is_empty() {
                    self.git.set_remote(url, &self.ctx);
                }
            }
            Dialog::Clone { url, parent } => {
                let url = url.trim().to_string();
                let Some(parent) = parent else {
                    self.error("Choose a folder to clone into");
                    return;
                };
                if url.is_empty() {
                    return;
                }
                let dest = parent.join(git::repo_name(&url));
                let occupied = dest.exists() && dest.read_dir().map_or(true, |mut d| d.next().is_some());
                if occupied {
                    self.error(format!("{} already exists and isn't empty", dest.display()));
                    return;
                }
                self.git.clone_repo(url, dest, &self.ctx);
            }
            Dialog::EmptyTrash => {
                let Some(v) = &mut self.vault else { return };
                match v.empty_trash() {
                    Ok(()) => self.info("Trash emptied"),
                    Err(e) => self.error(format!("Could not empty the trash: {e}")),
                }
                self.refresh_trash();
            }
            Dialog::DeleteForever { name } => {
                let Some(v) = &mut self.vault else { return };
                if let Err(e) = v.delete_forever(&name) {
                    self.error(format!("Could not delete: {e}"));
                }
                self.refresh_trash();
            }
        }
    }

    /// Opens another vault from the switcher. Unsynced changes in the one being left are
    /// pushed in the background so they aren't stranded until it's opened again.
    pub(crate) fn switch_repo(&mut self, path: PathBuf) {
        if self.vault.as_ref().is_some_and(|v| v.root == path) {
            return;
        }
        if !path.is_dir() {
            self.error(format!("{} no longer exists. Remove it from the list in Settings.", path.display()));
            return;
        }
        self.save_now();
        let has_remote = self.git.status.as_ref().is_some_and(|s| s.is_repo && s.remote.is_some());
        if self.unsynced && has_remote && self.git.busy.is_none() {
            if let Some(v) = &self.vault {
                let root = v.root.clone();
                std::thread::spawn(move || {
                    let _ = git::sync(&root);
                });
            }
        }
        self.open_vault(path);
    }

    fn on_close(&mut self) {
        self.save_now();
        let is_repo = self.git.status.as_ref().is_some_and(|s| s.is_repo);
        if !(self.s.sync_on_close && self.unsynced && is_repo && self.git.busy.is_none()) {
            return;
        }
        if let Some(v) = &self.vault {
            // Give the sync a bounded amount of time so closing never hangs for long.
            let root = v.root.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(git::sync(&root));
            });
            let _ = rx.recv_timeout(Duration::from_secs(20));
            self.unsynced = false;
        }
    }

    // ---------------------------------------------------------------------
    // Per-frame plumbing
    // ---------------------------------------------------------------------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let cmd_alt = Modifiers::COMMAND | Modifiers::ALT;
        let cmd_alt_shift = Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT;
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        let has_vault = self.vault.is_some();
        let editing = self.note.is_some() && self.page == Page::Notes && self.s.view != View::Preview;
        let no_modal =
            self.search.is_none() && self.dialog.is_none() && self.image_zoom.is_none() && self.tab_switcher.is_none();

        // More specific combinations first; consume_shortcut ignores extra Shift.
        if hit(cmd_shift, Key::F) && has_vault {
            self.actions.push(Action::Search);
        }
        if hit(cmd, Key::F) && self.note.is_some() && self.page == Page::Notes {
            self.actions.push(Action::Find);
        }
        if hit(cmd_shift, Key::S) {
            self.actions.push(Action::Sync);
        }
        if hit(cmd_shift, Key::N) && has_vault {
            let folder = self.current_folder();
            self.actions.push(Action::NewFolder(folder));
        }
        if hit(cmd_shift, Key::D) && has_vault {
            self.actions.push(Action::DailyNote);
        }
        if no_modal && self.s.show_tabs && has_vault {
            if hit(cmd_alt_shift, Key::ArrowLeft) {
                self.actions.push(Action::MoveTabLeft);
            }
            if hit(cmd_alt_shift, Key::ArrowRight) {
                self.actions.push(Action::MoveTabRight);
            }
            if hit(cmd_shift, Key::O) {
                self.actions.push(Action::OpenTabSwitcher(false, false));
            }
            if hit(cmd_shift, Key::T) {
                self.actions.push(Action::ReopenClosedTab);
            }
            if hit(cmd_shift, Key::OpenBracket) || hit(Modifiers::CTRL, Key::PageUp) {
                self.actions.push(Action::PrevTab);
            }
            if hit(cmd_shift, Key::CloseBracket) || hit(Modifiers::CTRL, Key::PageDown) {
                self.actions.push(Action::NextTab);
            }
        }
        if hit(cmd_alt, Key::ArrowLeft) {
            self.actions.push(Action::Back);
        }
        if hit(cmd_alt, Key::ArrowRight) {
            self.actions.push(Action::Forward);
        }
        if hit(cmd, Key::H) && self.note.is_some() && self.page == Page::Notes {
            self.actions.push(Action::FindReplace);
        }
        if (hit(cmd, Key::K) || hit(cmd, Key::P) || hit(cmd, Key::O)) && has_vault {
            self.actions.push(Action::Search);
        }
        if hit(cmd, Key::N) && has_vault {
            let folder = self.current_folder();
            self.actions.push(Action::NewNote(folder));
        }
        if hit(cmd, Key::S) {
            self.actions.push(Action::Save);
        }
        if hit(cmd, Key::E) && self.note.is_some() {
            self.actions.push(Action::ToggleView);
        }
        if hit(cmd, Key::Backslash) {
            self.s.show_sidebar = !self.s.show_sidebar;
        }
        if no_modal && self.s.show_tabs && has_vault {
            if hit(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) {
                self.actions.push(Action::OpenTabSwitcher(true, true));
            } else if hit(Modifiers::CTRL, Key::Tab) {
                self.actions.push(Action::OpenTabSwitcher(false, true));
            }
            let num_keys = [
                Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9,
            ];
            for (idx, k) in num_keys.into_iter().enumerate() {
                if hit(cmd, k) {
                    self.actions.push(Action::SwitchTab(idx));
                    break;
                }
            }
        }
        if no_modal
            && self.page != Page::Notes
            && !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.actions.push(Action::Page(Page::Notes));
        }
        if no_modal && hit(cmd, Key::W) {
            if self.s.show_tabs && self.page == Page::Notes {
                if let Some(rel) = self.note.as_ref().map(|n| n.rel.clone()) {
                    self.actions.push(Action::CloseTab(rel));
                } else {
                    #[cfg(target_os = "macos")]
                    if self.s.keep_in_dock {
                        self.save_now();
                        crate::reveal::hide_app();
                    }
                }
            } else {
                #[cfg(target_os = "macos")]
                if self.s.keep_in_dock {
                    self.save_now();
                    crate::reveal::hide_app();
                }
            }
        }
        if editing && self.search.is_none() && self.dialog.is_none() {
            if hit(cmd, Key::B) {
                self.actions.push(Action::Format(editor::Op::Bold));
            }
            if hit(cmd, Key::I) {
                self.actions.push(Action::Format(editor::Op::Italic));
            }
        }
    }

    fn timers(&mut self, ctx: &egui::Context) {
        if let (Some(n), Some(prev)) = (&self.note, &self.preview_tab) {
            if n.rel == *prev && (n.edited.is_some() || n.text != n.saved) {
                self.preview_tab = None;
            }
        }
        if let Some(elapsed) = self.note.as_ref().and_then(|n| n.edited).map(|t| t.elapsed()) {
            if elapsed >= AUTOSAVE_DELAY {
                self.save_now();
            } else {
                ctx.request_repaint_after(AUTOSAVE_DELAY - elapsed);
            }
        }

        // Pick up edits made outside the app when the window regains focus.
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused && self.vault.is_some() {
            self.rescan();
            self.git.refresh(ctx);
        }
        self.focused = focused;

        let is_repo = self.git.status.as_ref().is_some_and(|s| s.is_repo);
        if is_repo && self.s.auto_sync_minutes > 0 {
            let due = self.last_sync + Duration::from_secs(u64::from(self.s.auto_sync_minutes) * 60);
            let now = Instant::now();
            if now >= due {
                if self.git.busy.is_none() {
                    self.sync();
                }
            } else {
                ctx.request_repaint_after(due - now);
            }
        }

        self.toasts.retain(|t| t.err || t.at.elapsed() < TOAST_TIME);
        if let Some(next) = self.toasts.iter().filter(|t| !t.err).map(|t| TOAST_TIME.saturating_sub(t.at.elapsed())).min() {
            ctx.request_repaint_after(next);
        }
        // Keeps "edited 2 min ago" and the sync time current.
        ctx.request_repaint_after(Duration::from_secs(30));
    }

    /// Ctrl/Cmd+V with an image on the clipboard pastes it into the open note.
    ///
    /// egui only pastes text: when the clipboard has none, the key press is swallowed and
    /// nothing reaches the app except the V key's release. So a release of V without a
    /// press that egui saw means a paste command found no text.
    fn handle_paste(&mut self, ctx: &egui::Context) {
        let mut paste = false;
        ctx.input(|i| {
            for event in &i.events {
                match event {
                    egui::Event::Key { key: egui::Key::V, pressed: true, .. } => self.v_down = true,
                    egui::Event::Key { key: egui::Key::V, pressed: false, .. } => {
                        paste |= !std::mem::take(&mut self.v_down);
                    }
                    _ => {}
                }
            }
        });
        if paste && self.page == Page::Notes && self.note.is_some() && self.dialog.is_none() && self.search.is_none() {
            self.paste_image();
        }
    }

    /// Images dropped onto the window go into the open note.
    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if dropped.is_empty() {
            return;
        }
        // Images are shown in the note; other files are attached as links.
        let files: Vec<PathBuf> = dropped.into_iter().filter(|p| p.is_file()).collect();
        if !files.is_empty() {
            self.actions.push(Action::AttachFiles(Some(files)));
        }
    }

    fn replace_one(&mut self) {
        let (query, replacement, current) = match &self.find {
            Some(f) if !f.query.is_empty() => (f.query.clone(), f.replace.clone(), f.current),
            _ => return,
        };
        let (rel, old_text, new_text, cursor) = {
            let Some(n) = &mut self.note else { return };
            let matches = find_matches(&n.text, &query);
            if matches.is_empty() {
                return;
            }
            let idx = current % matches.len();
            let (s, e) = matches[idx];
            let old = n.text.clone();
            let mut next = String::with_capacity(n.text.len() + replacement.len());
            next.push_str(&n.text[..s]);
            next.push_str(&replacement);
            next.push_str(&n.text[e..]);
            let c_start = next[..s].chars().count();
            let c_end = c_start + replacement.chars().count();
            let rel = n.rel.clone();
            n.text = next.clone();
            n.edited = Some(Instant::now());
            (rel, old, next, (c_start, c_end))
        };
        self.push_undo_snapshot(&rel, old_text, cursor);
        if let Some(f) = &mut self.find {
            let remaining = find_matches(&new_text, &query).len();
            if remaining > 0 {
                f.current %= remaining;
            } else {
                f.current = 0;
            }
            f.jump = true;
        }
    }

    fn replace_all(&mut self) {
        let (query, replacement) = match &self.find {
            Some(f) if !f.query.is_empty() => (f.query.clone(), f.replace.clone()),
            _ => return,
        };
        let (rel, old_text, count) = {
            let Some(n) = &mut self.note else { return };
            let (next, count) = replace_all_matches(&n.text, &query, &replacement);
            if count == 0 {
                return;
            }
            let old = std::mem::replace(&mut n.text, next);
            n.edited = Some(Instant::now());
            (n.rel.clone(), old, count)
        };
        self.push_undo_snapshot(&rel, old_text, (0, 0));
        if let Some(f) = &mut self.find {
            f.current = 0;
            f.jump = true;
        }
        self.info(format!("Replaced {count} occurrence{}", if count == 1 { "" } else { "s" }));
    }

    fn open_daily_note(&mut self) {
        let date = crate::time::today();
        let folder = self.s.daily_folder.trim().trim_matches('/').to_string();
        let rel = vault::join(&folder, &format!("{date}.md"));
        let created = {
            let Some(v) = &mut self.vault else { return };
            if v.index_of(&rel).is_some() {
                false
            } else {
                if !folder.is_empty() {
                    if let Err(e) = std::fs::create_dir_all(v.path(&folder)) {
                        self.error(format!("Could not create daily folder: {e}"));
                        return;
                    }
                }
                if let Err(e) = std::fs::write(v.path(&rel), format!("# {date}\n\n")) {
                    self.error(format!("Could not create daily note: {e}"));
                    return;
                }
                v.rescan();
                true
            }
        };
        if created {
            self.unsynced = true;
        }
        self.open(&rel, true);
        if created {
            self.cursor_to_end();
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match (&self.note, &self.vault) {
            (Some(n), _) if self.page == Page::Notes => format!("{} - KartaMD", vault::stem(&n.rel)),
            (_, Some(v)) => format!("{} - KartaMD", vault_name(v)),
            _ => "KartaMD".to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.dev_before(&ctx);
        self.poll_git();
        if let Some(note) = self.updater.poll() {
            self.info(note);
        }
        self.shortcuts(&ctx);
        self.timers(&ctx);
        self.handle_drops(&ctx);
        self.handle_paste(&ctx);

        self.narrow = ctx.content_rect().width() < 720.0;
        if self.narrow && self.s.view == View::Split {
            self.s.view = View::Edit;
        }

        self.layout(ui);

        self.search_ui(&ctx);
        self.tab_switcher_ui(&ctx);
        self.dialog_ui(&ctx);
        self.image_zoom_ui(&ctx);
        self.toasts_ui(&ctx);
        self.drop_overlay(&ctx);
        self.process_actions();
        self.update_title(&ctx);

        if ctx.input(|i| i.viewport().close_requested()) {
            #[cfg(target_os = "macos")]
            if self.s.keep_in_dock && self.restart.is_none() && self.dev.is_none() {
                self.save_now();
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                crate::reveal::hide_app();
            } else {
                self.on_close();
            }
            #[cfg(not(target_os = "macos"))]
            self.on_close();
        }
        self.dev_after(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.s);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.on_close();
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        let p = theme::palette_for(visuals.dark_mode);
        p.bg.to_normalized_gamma_f32()
    }
}

pub(crate) fn vault_name(v: &Vault) -> String {
    v.root.file_name().map_or_else(|| v.root.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn v_is_note(rel: &str) -> bool {
    rel.to_ascii_lowercase().ends_with(".md")
}

fn normalize(raw: String) -> (String, bool) {
    if raw.contains("\r\n") {
        (raw.replace("\r\n", "\n"), true)
    } else {
        (raw, false)
    }
}

pub(crate) fn collect_dirs(dir: &vault::Dir, out: &mut BTreeSet<String>) {
    for d in &dir.dirs {
        out.insert(d.rel.clone());
        collect_dirs(d, out);
    }
}

pub(crate) fn has_expanded_dir(dir: &vault::Dir, expanded: &BTreeSet<String>) -> bool {
    dir.dirs.iter().any(|d| expanded.contains(&d.rel) || has_expanded_dir(d, expanded))
}

/// Unicode-safe case-insensitive search returning `(byte_start, byte_end)` pairs in `text`.
pub(crate) fn find_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    if query.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let needle = query.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hay = String::with_capacity(text.len());
    let mut byte_map = Vec::with_capacity(text.len() + 1);
    for (orig_idx, ch) in text.char_indices() {
        for lc in ch.to_lowercase() {
            let len = lc.len_utf8();
            hay.push(lc);
            for _ in 0..len {
                byte_map.push(orig_idx);
            }
        }
    }
    byte_map.push(text.len());

    let mut out = Vec::new();
    let mut from = 0;
    while let Some(pos) = hay[from..].find(&needle) {
        let s = from + pos;
        let e = s + needle.len();
        let orig_s = byte_map[s];
        let orig_e = byte_map[e];
        if orig_s < orig_e && text.is_char_boundary(orig_s) && text.is_char_boundary(orig_e) {
            out.push((orig_s, orig_e));
        }
        from = e;
    }
    out
}

pub(crate) fn replace_all_matches(text: &str, query: &str, replacement: &str) -> (String, usize) {
    let matches = find_matches(text, query);
    if matches.is_empty() {
        return (text.to_string(), 0);
    }
    let count = matches.len();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for (s, e) in matches {
        out.push_str(&text[cursor..s]);
        out.push_str(replacement);
        cursor = e;
    }
    out.push_str(&text[cursor..]);
    (out, count)
}

fn wiki_link_for(v: &Vault, rel: &str) -> String {
    let stem = vault::stem(rel);
    let same_name = v.notes.iter().filter(|n| n.name.eq_ignore_ascii_case(&stem)).count();
    if same_name > 1 {
        let without_md = rel.strip_suffix(".md").or_else(|| rel.strip_suffix(".MD")).unwrap_or(rel);
        format!("[[{without_md}]]")
    } else {
        format!("[[{stem}]]")
    }
}

/// Opens `rel` in `tabs`, reusing the current preview tab slot when `preview` is true.
/// Returns the replaced preview tab path, if any.
fn open_tab(tabs: &mut Vec<String>, preview_tab: &mut Option<String>, rel: &str, preview: bool) -> Option<String> {
    if tabs.iter().any(|t| t == rel) {
        if !preview && preview_tab.as_deref() == Some(rel) {
            *preview_tab = None;
        }
        return None;
    }
    if preview {
        if let Some(old) = preview_tab.take() {
            if let Some(idx) = tabs.iter().position(|t| t == &old) {
                tabs[idx] = rel.to_string();
                *preview_tab = Some(rel.to_string());
                return Some(old);
            }
        }
        tabs.push(rel.to_string());
        *preview_tab = Some(rel.to_string());
        None
    } else {
        tabs.push(rel.to_string());
        None
    }
}

fn push_closed_tab(closed: &mut Vec<String>, rel: &str) {
    closed.retain(|t| t != rel);
    closed.push(rel.to_string());
    if closed.len() > 20 {
        let extra = closed.len() - 20;
        closed.drain(0..extra);
    }
}

fn touch_mru(mru: &mut Vec<String>, rel: &str) {
    mru.retain(|t| t != rel);
    mru.insert(0, rel.to_string());
}

fn ordered_mru_tabs(tabs: &[String], mru: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(tabs.len());
    for m in mru {
        if tabs.iter().any(|t| t == m) && !out.contains(m) {
            out.push(m.clone());
        }
    }
    for t in tabs {
        if !out.contains(t) {
            out.push(t.clone());
        }
    }
    out
}

fn move_tab(tabs: &mut [String], rel: &str, delta: isize) -> bool {
    let Some(pos) = tabs.iter().position(|t| t == rel) else { return false };
    let target = pos as isize + delta;
    if target < 0 || target >= tabs.len() as isize {
        return false;
    }
    tabs.swap(pos, target as usize);
    true
}

/// Removes `rel` from `tabs`. If `rel` was active, returns `Some(next_active)`.
fn remove_tab(tabs: &mut Vec<String>, rel: &str, active: Option<&str>) -> Option<Option<String>> {
    let pos = tabs.iter().position(|t| t == rel)?;
    tabs.remove(pos);
    if active == Some(rel) {
        let next = if tabs.is_empty() {
            None
        } else {
            Some(tabs[pos.min(tabs.len() - 1)].clone())
        };
        Some(next)
    } else {
        None
    }
}

fn relocate_tabs(tabs: &mut Vec<String>, rel: &str, new_rel: &str) {
    let prefix = format!("{rel}/");
    let mut out = Vec::with_capacity(tabs.len());
    for t in tabs.drain(..) {
        let updated = if t == rel {
            new_rel.to_string()
        } else if let Some(rest) = t.strip_prefix(&prefix) {
            format!("{new_rel}/{rest}")
        } else {
            t
        };
        if !out.contains(&updated) {
            out.push(updated);
        }
    }
    *tabs = out;
}

fn format_path(root: &std::path::Path, rel: &str, relative: bool) -> String {
    if relative {
        return if rel.is_empty() { ".".to_string() } else { rel.replace('\\', "/") };
    }
    let full = if rel.is_empty() { root.to_path_buf() } else { root.join(rel) };
    let full = if full.is_absolute() {
        full
    } else {
        std::env::current_dir().map(|cwd| cwd.join(&full)).unwrap_or(full)
    };
    if cfg!(windows) {
        full.to_string_lossy().replace('/', "\\")
    } else {
        full.to_string_lossy().into_owned()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(restart) = self.restart.take() {
            restart.spawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn formats_relative_paths() {
        let root = Path::new("/tmp/vault");
        assert_eq!(format_path(root, "sub/note.md", true), "sub/note.md");
        assert_eq!(format_path(root, "sub/nested", true), "sub/nested");
        assert_eq!(format_path(root, "", true), ".");
    }

    #[test]
    fn formats_absolute_paths() {
        let root = Path::new("/tmp/vault");
        assert_eq!(format_path(root, "sub/note.md", false), "/tmp/vault/sub/note.md");
        assert_eq!(format_path(root, "", false), "/tmp/vault");
    }

    #[test]
    fn finds_matches_case_insensitive_and_unicode() {
        assert!(find_matches("hola", "").is_empty());
        assert!(find_matches("", "hola").is_empty());
        let text = "Árbol grande, árbol pequeño y Ñandú con ñandú";
        let tree_hits: Vec<&str> = find_matches(text, "árbol").into_iter().map(|(s, e)| &text[s..e]).collect();
        assert_eq!(tree_hits, vec!["Árbol", "árbol"]);
        let nandu_hits: Vec<&str> = find_matches(text, "ÑANDÚ").into_iter().map(|(s, e)| &text[s..e]).collect();
        assert_eq!(nandu_hits, vec!["Ñandú", "ñandú"]);
        let ascii = "foo Foo FOO";
        assert_eq!(find_matches(ascii, "foo"), vec![(0, 3), (4, 7), (8, 11)]);
    }

    #[test]
    fn collects_and_detects_expanded_dirs() {
        let tree = vault::Dir {
            name: String::new(),
            rel: String::new(),
            dirs: vec![
                vault::Dir {
                    name: "a".into(),
                    rel: "a".into(),
                    dirs: vec![vault::Dir { name: "b".into(), rel: "a/b".into(), dirs: Vec::new(), notes: Vec::new() }],
                    notes: Vec::new(),
                },
                vault::Dir { name: "c".into(), rel: "c".into(), dirs: Vec::new(), notes: Vec::new() },
            ],
            notes: Vec::new(),
        };
        let mut expanded = BTreeSet::new();
        assert!(!has_expanded_dir(&tree, &expanded));
        expanded.insert("stale".into());
        assert!(!has_expanded_dir(&tree, &expanded));
        expanded.insert("a/b".into());
        assert!(has_expanded_dir(&tree, &expanded));
        collect_dirs(&tree, &mut expanded);
        assert!(expanded.contains("a"));
        assert!(expanded.contains("a/b"));
        assert!(expanded.contains("c"));
    }

    #[test]
    fn word_wrap_defaults_to_true() {
        let def = Settings::default();
        assert!(def.word_wrap);
        assert!(def.readable_width);
        assert!(def.render_mermaid);
        assert!(def.keep_in_dock);
        assert!(def.show_tabs);
        assert!(def.preview_tabs);
        assert_eq!(def.right_tab, RightTab::Links);
        assert_eq!(def.sidebar_tab, SidebarTab::Files);
        assert_eq!(def.daily_folder, "Daily");
        let parsed: Settings = serde_json::from_str("{}").unwrap();
        assert!(parsed.word_wrap);
        assert!(parsed.readable_width);
        assert!(parsed.render_mermaid);
        assert!(parsed.keep_in_dock);
        assert!(parsed.show_tabs);
        assert!(parsed.preview_tabs);
        assert_eq!(parsed.right_tab, RightTab::Links);
        assert_eq!(parsed.sidebar_tab, SidebarTab::Files);
        assert_eq!(parsed.daily_folder, "Daily");
    }

    #[test]
    fn replaces_all_matches_case_insensitive() {
        let (out, count) = replace_all_matches("Árbol y árbol y roca", "árbol", "pino");
        assert_eq!(count, 2);
        assert_eq!(out, "pino y pino y roca");
        let (same, zero) = replace_all_matches("hola", "adios", "x");
        assert_eq!(zero, 0);
        assert_eq!(same, "hola");
    }

    #[test]
    fn menu_config_defaults_and_deserialization() {
        let def = MenuConfig::default();
        assert!(!def.note_context.export_md);
        assert!(!def.note_context.export_txt);
        assert!(!def.note_header.export_md);
        assert!(!def.note_header.export_txt);
        assert!(def.note_context.pin);
        assert!(def.note_context.copy_path);
        assert!(def.note_header.word_wrap);
        assert!(def.folder_context.open_terminal);
        assert!(def.vault_header.reload);
        let parsed: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(parsed.menus, def);
    }

    #[test]
    fn tab_helpers_open_close_and_relocate() {
        let mut tabs = Vec::new();
        let mut preview = None;
        open_tab(&mut tabs, &mut preview, "a.md", false);
        open_tab(&mut tabs, &mut preview, "dir/b.md", false);
        open_tab(&mut tabs, &mut preview, "a.md", false);
        assert_eq!(tabs, vec!["a.md", "dir/b.md"]);

        assert_eq!(remove_tab(&mut tabs, "dir/b.md", Some("a.md")), None);
        assert_eq!(tabs, vec!["a.md"]);

        open_tab(&mut tabs, &mut preview, "dir/b.md", false);
        open_tab(&mut tabs, &mut preview, "dir/c.md", false);
        assert_eq!(remove_tab(&mut tabs, "dir/b.md", Some("dir/b.md")), Some(Some("dir/c.md".into())));
        relocate_tabs(&mut tabs, "dir", "moved");
        assert_eq!(tabs, vec!["a.md", "moved/c.md"]);
        assert_eq!(remove_tab(&mut tabs, "moved/c.md", Some("moved/c.md")), Some(Some("a.md".into())));
        assert_eq!(remove_tab(&mut tabs, "a.md", Some("a.md")), Some(None));
        assert!(tabs.is_empty());
    }

    #[test]
    fn preview_tab_replace_and_promote() {
        let mut tabs = Vec::new();
        let mut preview = None;

        // Open A as preview
        assert_eq!(open_tab(&mut tabs, &mut preview, "a.md", true), None);
        assert_eq!(tabs, vec!["a.md"]);
        assert_eq!(preview.as_deref(), Some("a.md"));

        // Opening B as preview replaces A
        assert_eq!(open_tab(&mut tabs, &mut preview, "b.md", true), Some("a.md".into()));
        assert_eq!(tabs, vec!["b.md"]);
        assert_eq!(preview.as_deref(), Some("b.md"));

        // Promoting B makes it permanent
        assert_eq!(open_tab(&mut tabs, &mut preview, "b.md", false), None);
        assert_eq!(tabs, vec!["b.md"]);
        assert_eq!(preview, None);

        // Opening C as preview keeps permanent B
        assert_eq!(open_tab(&mut tabs, &mut preview, "c.md", true), None);
        assert_eq!(tabs, vec!["b.md", "c.md"]);
        assert_eq!(preview.as_deref(), Some("c.md"));

        // Clicking permanent B again keeps C as preview
        assert_eq!(open_tab(&mut tabs, &mut preview, "b.md", true), None);
        assert_eq!(tabs, vec!["b.md", "c.md"]);
        assert_eq!(preview.as_deref(), Some("c.md"));

        // Opening D as preview replaces C
        assert_eq!(open_tab(&mut tabs, &mut preview, "d.md", true), Some("c.md".into()));
        assert_eq!(tabs, vec!["b.md", "d.md"]);
        assert_eq!(preview.as_deref(), Some("d.md"));
    }

    #[test]
    fn tab_mru_and_reorder_helpers() {
        let mut mru = Vec::new();
        touch_mru(&mut mru, "a.md");
        touch_mru(&mut mru, "b.md");
        touch_mru(&mut mru, "c.md");
        touch_mru(&mut mru, "a.md");
        assert_eq!(mru, vec!["a.md", "c.md", "b.md"]);

        let mut tabs = vec!["b.md".into(), "c.md".into(), "d.md".into(), "a.md".into()];
        assert_eq!(ordered_mru_tabs(&tabs, &mru), vec!["a.md", "c.md", "b.md", "d.md"]);

        assert!(!move_tab(&mut tabs, "b.md", -1));
        assert!(move_tab(&mut tabs, "b.md", 1));
        assert_eq!(tabs, vec!["c.md", "b.md", "d.md", "a.md"]);
        assert!(!move_tab(&mut tabs, "a.md", 1));
        assert!(move_tab(&mut tabs, "a.md", -1));
        assert_eq!(tabs, vec!["c.md", "b.md", "a.md", "d.md"]);

        let mut closed = Vec::new();
        for i in 0..25 {
            push_closed_tab(&mut closed, &format!("{i}.md"));
        }
        assert_eq!(closed.len(), 20);
        assert_eq!(closed.first().map(String::as_str), Some("5.md"));
        assert_eq!(closed.last().map(String::as_str), Some("24.md"));
    }
}

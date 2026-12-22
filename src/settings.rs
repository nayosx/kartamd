//! Persistent application settings and UI menu configuration.

use crate::theme;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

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
    pub tabs_by_vault: BTreeMap<String, Vec<String>>,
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
            tabs_by_vault: BTreeMap::new(),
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

#[cfg(test)]
mod tests {
    use super::*;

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
}

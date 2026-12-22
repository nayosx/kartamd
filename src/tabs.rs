//! Tab list, preview tab, closed-tab stack, and MRU switcher helpers.

pub(crate) struct TabSwitcher {
    pub items: Vec<String>,
    pub selected: usize,
    pub hold_ctrl: bool,
}

/// Opens `rel` in `tabs`, reusing the current preview tab slot when `preview` is true.
/// Returns the replaced preview tab path, if any.
pub(crate) fn open_tab(
    tabs: &mut Vec<String>,
    preview_tab: &mut Option<String>,
    rel: &str,
    preview: bool,
) -> Option<String> {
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

pub(crate) fn push_closed_tab(closed: &mut Vec<String>, rel: &str) {
    closed.retain(|t| t != rel);
    closed.push(rel.to_string());
    if closed.len() > 20 {
        let extra = closed.len() - 20;
        closed.drain(0..extra);
    }
}

pub(crate) fn touch_mru(mru: &mut Vec<String>, rel: &str) {
    mru.retain(|t| t != rel);
    mru.insert(0, rel.to_string());
}

pub(crate) fn ordered_mru_tabs(tabs: &[String], mru: &[String]) -> Vec<String> {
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

pub(crate) fn move_tab(tabs: &mut [String], rel: &str, delta: isize) -> bool {
    let Some(pos) = tabs.iter().position(|t| t == rel) else { return false };
    let target = pos as isize + delta;
    if target < 0 || target >= tabs.len() as isize {
        return false;
    }
    tabs.swap(pos, target as usize);
    true
}

/// Removes `rel` from `tabs`. If `rel` was active, returns `Some(next_active)`.
pub(crate) fn remove_tab(tabs: &mut Vec<String>, rel: &str, active: Option<&str>) -> Option<Option<String>> {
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

pub(crate) fn relocate_tabs(tabs: &mut Vec<String>, rel: &str, new_rel: &str) {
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

#[cfg(test)]
mod tests {
    use super::*;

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

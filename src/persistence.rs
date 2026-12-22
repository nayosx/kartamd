//! Note persistence, external-conflict handling, line-ending normalization, and retry backoff.

use crate::app::{Action, App, Dialog};
use crate::vault;
use std::time::{Duration, Instant};

impl App {
    pub(crate) fn save_now(&mut self) -> bool {
        self.save_now_inner(false)
    }

    pub(crate) fn save_now_inner(&mut self, force: bool) -> bool {
        let (rel, out, text_snapshot, expected) = {
            let (Some(_), Some(n)) = (&self.vault, self.note.as_mut()) else {
                return true;
            };
            n.edited = None;
            if n.text == n.saved {
                n.save_error = None;
                n.external_conflict = false;
                n.retry_after = None;
                n.retry_count = 0;
                return true;
            }
            let out = if n.crlf { n.text.replace('\n', "\r\n") } else { n.text.clone() };
            (n.rel.clone(), out, n.text.clone(), if force { None } else { n.disk_stamp })
        };

        let result = match self.vault.as_mut() {
            Some(v) => v.save_checked(&rel, &out, expected),
            None => return true,
        };

        match result {
            Ok(new_stamp) => {
                if let Some(n) = self.note.as_mut().filter(|n| n.rel == rel) {
                    n.saved = text_snapshot;
                    n.disk_stamp = Some(new_stamp);
                    n.save_error = None;
                    n.external_conflict = false;
                    n.retry_after = None;
                    n.retry_count = 0;
                }
                if self.preview_tab.as_deref() == Some(rel.as_str()) {
                    self.preview_tab = None;
                }
                self.unsynced = true;
                true
            }
            Err(vault::SaveError::ExternalChange { .. }) => {
                if let Some(n) = self.note.as_mut().filter(|n| n.rel == rel) {
                    n.external_conflict = true;
                    n.retry_after = None;
                    n.save_error = Some("Modified outside KartaMD".to_string());
                }
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog::ExternalConflict { rel: rel.clone() });
                }
                self.error(format!("Conflict saving {rel}: file changed on disk"));
                false
            }
            Err(vault::SaveError::Io(e)) => {
                let err_str = e.to_string();
                if let Some(n) = self.note.as_mut().filter(|n| n.rel == rel) {
                    n.retry_count = n.retry_count.saturating_add(1);
                    n.retry_after = retry_delay(n.retry_count).map(|d| Instant::now() + d);
                    n.save_error = Some(err_str.clone());
                }
                self.toast(
                    format!("Could not save {rel}: {err_str}"),
                    true,
                    Some(("Retry".to_string(), Action::Save)),
                );
                false
            }
        }
    }

    pub(crate) fn save_conflict_copy(&mut self) {
        let copy_info = self.note.as_ref().map(|n| {
            let out = if n.crlf { n.text.replace('\n', "\r\n") } else { n.text.clone() };
            (n.rel.clone(), out)
        });
        let Some((rel, out)) = copy_info else { return };
        let created = match self.vault.as_mut() {
            Some(v) => {
                let folder = vault::parent(&rel);
                let base = format!("{} (local)", vault::stem(&rel));
                let mut n = 0;
                let new_rel = loop {
                    let name = if n == 0 {
                        format!("{base}.md")
                    } else {
                        format!("{base} {n}.md")
                    };
                    let cand = vault::join(folder, &name);
                    if !v.path(&cand).exists() {
                        break cand;
                    }
                    n += 1;
                };
                vault::atomic_write(&v.path(&new_rel), out.as_bytes()).map(|()| {
                    v.rescan();
                    new_rel
                })
            }
            None => return,
        };
        match created {
            Ok(new_rel) => {
                self.unsynced = true;
                // Reload original note clean so switching to the saved copy won't trigger conflict again.
                if let (Some(v), Some(n)) = (&self.vault, &mut self.note) {
                    if let Ok((raw, stamp)) = v.read_with_stamp(&rel) {
                        let (text, crlf) = normalize(raw);
                        n.text = text.clone();
                        n.saved = text;
                        n.crlf = crlf;
                        n.disk_stamp = Some(stamp);
                        n.save_error = None;
                        n.external_conflict = false;
                        n.retry_after = None;
                        n.retry_count = 0;
                        n.touch();
                    }
                }
                self.open(&new_rel, true);
                self.info(format!("Saved copy as {}", vault::stem(&new_rel)));
            }
            Err(e) => self.error(format!("Could not save copy: {e}")),
        }
    }

    pub(crate) fn reload_from_disk(&mut self) {
        let Some(rel) = self.note.as_ref().map(|n| n.rel.clone()) else { return };
        if let Some(v) = &self.vault {
            match v.read_with_stamp(&rel) {
                Ok((raw, stamp)) => {
                    let (text, crlf) = normalize(raw);
                    if let Some(n) = &mut self.note {
                        n.text = text.clone();
                        n.saved = text;
                        n.crlf = crlf;
                        n.edited = None;
                        n.disk_stamp = Some(stamp);
                        n.save_error = None;
                        n.external_conflict = false;
                        n.retry_after = None;
                        n.retry_count = 0;
                        n.touch();
                    }
                    self.info("Reloaded from disk");
                }
                Err(e) => self.error(format!("Could not reload {rel}: {e}")),
            }
        }
    }

    /// Picks up on-disk changes to the open note, unless it has unsaved edits.
    pub(crate) fn reload_current(&mut self) {
        let Some(v) = &self.vault else { return };
        let Some(n) = &mut self.note else { return };
        if n.text != n.saved {
            return;
        }
        match v.read_with_stamp(&n.rel) {
            Ok((raw, stamp)) => {
                let (text, crlf) = normalize(raw);
                if text != n.saved || n.disk_stamp != Some(stamp) {
                    n.text = text.clone();
                    n.saved = text;
                    n.crlf = crlf;
                    n.disk_stamp = Some(stamp);
                    n.save_error = None;
                    n.external_conflict = false;
                    n.touch();
                }
            }
            Err(_) => self.note = None,
        }
    }
}

pub(crate) fn normalize(raw: String) -> (String, bool) {
    if raw.contains("\r\n") {
        (raw.replace("\r\n", "\n"), true)
    } else {
        (raw, false)
    }
}

pub(crate) fn retry_delay(attempt: u8) -> Option<Duration> {
    match attempt {
        1 => Some(Duration::from_secs(2)),
        2 => Some(Duration::from_secs(4)),
        3 => Some(Duration::from_secs(8)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_retry_backoff_is_bounded() {
        assert_eq!(retry_delay(0), None);
        assert_eq!(retry_delay(1), Some(Duration::from_secs(2)));
        assert_eq!(retry_delay(2), Some(Duration::from_secs(4)));
        assert_eq!(retry_delay(3), Some(Duration::from_secs(8)));
        assert_eq!(retry_delay(4), None);
        assert_eq!(retry_delay(255), None);
    }

    #[test]
    fn normalize_preserves_lf_and_crlf_roundtrip() {
        let (lf, is_crlf) = normalize("a\nb\nc\n".to_string());
        assert!(!is_crlf);
        assert_eq!(lf, "a\nb\nc\n");

        let (crlf_norm, is_crlf) = normalize("a\r\nb\r\nc\r\n".to_string());
        assert!(is_crlf);
        assert_eq!(crlf_norm, "a\nb\nc\n");
        assert_eq!(crlf_norm.replace('\n', "\r\n"), "a\r\nb\r\nc\r\n");
    }
}

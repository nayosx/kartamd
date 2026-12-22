//! Offline Mermaid diagram rendering via `mermaid-rs-renderer` (SVG) displayed through
//! `egui_extras`'s `resvg` SVG loader. Diagrams are rendered on a background thread and
//! cached in memory by content + theme palette hash.

use crate::theme::Palette;
use eframe::egui::{self, Color32};
use mermaid_rs_renderer::{LayoutConfig, RenderOptions, Theme};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

const MAX_CACHE_ENTRIES: usize = 128;

#[derive(Clone)]
pub enum DiagramState {
    Loading,
    Ready { uri: String, bytes: Arc<[u8]> },
    Failed(String),
}

fn cache() -> &'static Mutex<HashMap<String, DiagramState>> {
    static CACHE: OnceLock<Mutex<HashMap<String, DiagramState>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

fn theme_for(p: &Palette, dark: bool) -> Theme {
    let mut t = if dark { Theme::dark() } else { Theme::modern() };
    t.font_family = "Inter, Helvetica, Arial, sans-serif".to_string();
    t.font_size = 14.0;
    t.background = hex(p.code_bg);
    t.primary_color = hex(p.surface);
    t.primary_text_color = hex(p.text);
    t.primary_border_color = hex(p.accent);
    t.line_color = hex(p.muted);
    t.secondary_color = hex(p.panel);
    t.tertiary_color = hex(p.hover);
    t.edge_label_background = hex(p.code_bg);
    t.cluster_background = hex(p.panel);
    t.cluster_border = hex(p.border);
    t.text_color = hex(p.text);
    t.sequence_actor_fill = hex(p.surface);
    t.sequence_actor_border = hex(p.accent);
    t.sequence_actor_line = hex(p.border);
    t.sequence_note_fill = hex(p.hover);
    t.sequence_note_border = hex(p.yellow);
    t.sequence_activation_fill = hex(p.panel);
    t.sequence_activation_border = hex(p.muted);
    t.pie_title_text_color = hex(p.text);
    t.pie_section_text_color = hex(p.text);
    t.pie_legend_text_color = hex(p.text);
    t.pie_stroke_color = hex(p.code_bg);
    t.pie_outer_stroke_color = hex(p.border);
    t.pie_colors = [
        hex(p.blue),
        hex(p.green),
        hex(p.orange),
        hex(p.purple),
        hex(p.aqua),
        hex(p.yellow),
        hex(p.red),
        hex(p.accent),
        hex(p.gray),
        hex(p.blue),
        hex(p.green),
        hex(p.orange),
    ];
    t
}

fn cache_key(source: &str, p: &Palette, dark: bool) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    hasher.update([u8::from(dark)]);
    for c in [p.bg, p.accent, p.text, p.code_bg] {
        hasher.update(c.to_array());
    }
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Renders Mermaid source to an SVG string using the active theme palette.
pub fn render_svg(source: &str, p: &Palette, dark: bool) -> Result<String, String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("Empty Mermaid diagram.".to_string());
    }
    let options = RenderOptions { theme: theme_for(p, dark), layout: LayoutConfig::default() };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        mermaid_rs_renderer::render_with_options(trimmed, options)
    }));
    match result {
        Ok(Ok(svg)) => Ok(svg),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("Could not render this Mermaid diagram.".to_string()),
    }
}

/// Returns the cached diagram state for `source`, starting a background render on cache miss.
pub fn render_cached(ctx: &egui::Context, source: &str, p: &Palette, dark: bool) -> DiagramState {
    let key = cache_key(source, p, dark);
    {
        let mut map = cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(state) = map.get(&key) {
            return state.clone();
        }
        if map.len() >= MAX_CACHE_ENTRIES {
            map.clear();
        }
        map.insert(key.clone(), DiagramState::Loading);
    }

    let source = source.to_string();
    let palette = *p;
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let state = match render_svg(&source, &palette, dark) {
            Ok(svg) => DiagramState::Ready {
                uri: format!("bytes://mermaid-{key}.svg"),
                bytes: Arc::from(svg.into_bytes()),
            },
            Err(err) => DiagramState::Failed(err),
        };
        cache().lock().unwrap_or_else(|e| e.into_inner()).insert(key, state);
        ctx.request_repaint();
    });
    DiagramState::Loading
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeName;

    #[test]
    fn renders_flowchart_and_sequence_svg() {
        let flow = "flowchart TD\n    A[Inicio] --> B{Decisión}\n    B -->|Sí| C[Fin]";
        let seq = "sequenceDiagram\n    Alice->>Bob: Hola\n    Bob-->>Alice: Listo";
        for dark in [false, true] {
            let p = ThemeName::Gruvbox.palette(dark);
            let svg_flow = render_svg(flow, &p, dark).expect("flowchart svg");
            assert!(svg_flow.contains("<svg"));
            assert!(svg_flow.contains("Inicio"));
            let svg_seq = render_svg(seq, &p, dark).expect("sequence svg");
            assert!(svg_seq.contains("<svg"));
            assert!(svg_seq.contains("Alice"));
        }
    }

    #[test]
    fn handles_empty_or_invalid_gracefully() {
        let p = ThemeName::Gruvbox.palette(true);
        assert!(render_svg("", &p, true).is_err());
        assert!(render_svg("   \n  ", &p, true).is_err());
        let _ = render_svg("@@@ not valid mermaid @@@", &p, true);
    }
}

//! Offline Mermaid diagram rendering via `mermaid-rs-renderer` (SVG) displayed through
//! `egui_extras`'s `resvg` SVG loader.
//!
//! Uses a fixed 2-worker reusable thread pool with a bounded, deduplicated, prioritized
//! queue, edit debounce, and a byte- and count-bounded LRU cache keyed by exact source +
//! theme palette. Evicted entries release their `egui` image cache entries via
//! `ctx.forget_image`.

use crate::theme::Palette;
use eframe::egui::{self, Color32};
use mermaid_rs_renderer::{LayoutConfig, Theme};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

const WORKER_COUNT: usize = 2;
const MAX_QUEUE: usize = 16;
const MAX_CACHE_ENTRIES: usize = 32;
const MAX_CACHE_BYTES: usize = 2 * 1024 * 1024;
const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_SVG_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_INLINE_RASTER_PX: f32 = 1600.0;
pub const MAX_ZOOM_RASTER_PX: f32 = 2048.0;
pub const EDIT_DEBOUNCE: Duration = Duration::from_millis(250);

#[derive(Clone, Debug)]
pub enum DiagramState {
    Loading,
    Ready { uri: String, bytes: Arc<[u8]>, size: Option<[f32; 2]> },
    Failed(String),
}

pub struct RenderRequest<'a> {
    pub note_rel: &'a str,
    pub block_idx: usize,
    pub source: &'a str,
    pub palette: &'a Palette,
    pub dark: bool,
    pub editing_since: Option<Instant>,
    pub visible: bool,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct PaletteKey([[u8; 4]; 17]);

impl PaletteKey {
    fn from_palette(p: &Palette) -> Self {
        PaletteKey([
            p.bg.to_array(),
            p.panel.to_array(),
            p.surface.to_array(),
            p.border.to_array(),
            p.text.to_array(),
            p.muted.to_array(),
            p.accent.to_array(),
            p.hover.to_array(),
            p.code_bg.to_array(),
            p.red.to_array(),
            p.green.to_array(),
            p.yellow.to_array(),
            p.blue.to_array(),
            p.purple.to_array(),
            p.aqua.to_array(),
            p.orange.to_array(),
            p.gray.to_array(),
        ])
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct CacheKey {
    source: String,
    dark: bool,
    palette: PaletteKey,
}

impl CacheKey {
    fn new(source: &str, p: &Palette, dark: bool) -> Self {
        CacheKey {
            source: source.to_string(),
            dark,
            palette: PaletteKey::from_palette(p),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct BlockSlot {
    note_rel: String,
    block_idx: usize,
}

struct CacheEntry {
    state: DiagramState,
    bytes_weight: usize,
    last_used: u64,
}

struct LruCache {
    entries: HashMap<CacheKey, CacheEntry>,
    clock: u64,
    total_bytes: usize,
    max_entries: usize,
    max_bytes: usize,
    evicted_uris: Vec<String>,
}

impl LruCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        LruCache {
            entries: HashMap::new(),
            clock: 0,
            total_bytes: 0,
            max_entries,
            max_bytes,
            evicted_uris: Vec::new(),
        }
    }

    fn bump(&mut self) -> u64 {
        self.clock = self.clock.wrapping_add(1);
        self.clock
    }

    fn get(&mut self, key: &CacheKey) -> Option<DiagramState> {
        let now = self.bump();
        let entry = self.entries.get_mut(key)?;
        entry.last_used = now;
        Some(entry.state.clone())
    }

    fn insert_loading(&mut self, key: CacheKey) {
        if self.entries.contains_key(&key) {
            return;
        }
        let now = self.bump();
        self.entries.insert(
            key,
            CacheEntry { state: DiagramState::Loading, bytes_weight: 0, last_used: now },
        );
        self.evict_if_needed();
    }

    fn remove_loading(&mut self, key: &CacheKey) {
        if matches!(self.entries.get(key).map(|e| &e.state), Some(DiagramState::Loading)) {
            self.entries.remove(key);
        }
    }

    fn complete(&mut self, key: CacheKey, state: DiagramState) {
        let weight = match &state {
            DiagramState::Loading => 0,
            DiagramState::Ready { bytes, .. } => bytes.len(),
            DiagramState::Failed(err) => err.len(),
        };
        let now = self.bump();
        if let Some(old) = self.entries.insert(key, CacheEntry { state, bytes_weight: weight, last_used: now }) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes_weight);
            if let DiagramState::Ready { uri, .. } = old.state {
                self.evicted_uris.push(uri);
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(weight);
        self.evict_if_needed();
    }

    fn evict_if_needed(&mut self) {
        while self.entries.len() > self.max_entries || self.total_bytes > self.max_bytes {
            let victim = self
                .entries
                .iter()
                .filter(|(_, e)| !matches!(e.state, DiagramState::Loading))
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            let Some(victim_key) = victim else {
                break;
            };
            if let Some(removed) = self.entries.remove(&victim_key) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.bytes_weight);
                if let DiagramState::Ready { uri, .. } = removed.state {
                    self.evicted_uris.push(uri);
                }
            }
        }
    }

    fn drain_evicted(&mut self) -> Vec<String> {
        std::mem::take(&mut self.evicted_uris)
    }

    #[cfg(test)]
    fn contains_uri(&self, target: &str) -> bool {
        self.entries.values().any(|e| matches!(&e.state, DiagramState::Ready { uri, .. } if uri == target))
    }

    fn clear(&mut self) -> Vec<String> {
        let mut uris = self.drain_evicted();
        for (_, entry) in self.entries.drain() {
            if let DiagramState::Ready { uri, .. } = entry.state {
                uris.push(uri);
            }
        }
        self.total_bytes = 0;
        uris
    }
}

struct Job {
    key: CacheKey,
    slot: Option<BlockSlot>,
    generation: u64,
    priority: u8,
    palette: Palette,
    ctx: Option<egui::Context>,
}

struct QueueState {
    queue: VecDeque<Job>,
    in_flight: HashSet<CacheKey>,
    slot_gen: HashMap<BlockSlot, u64>,
    last_ready: HashMap<BlockSlot, DiagramState>,
    uploaded_uris: HashSet<String>,
    stale_texture_uris: Vec<String>,
    next_gen: u64,
    next_uri_id: u64,
    cache: LruCache,
}

impl QueueState {
    fn new() -> Self {
        QueueState {
            queue: VecDeque::new(),
            in_flight: HashSet::new(),
            slot_gen: HashMap::new(),
            last_ready: HashMap::new(),
            uploaded_uris: HashSet::new(),
            stale_texture_uris: Vec::new(),
            next_gen: 1,
            next_uri_id: 1,
            cache: LruCache::new(MAX_CACHE_ENTRIES, MAX_CACHE_BYTES),
        }
    }

    fn drain_uris_to_forget(&mut self) -> Vec<String> {
        let mut to_forget = self.cache.drain_evicted();
        to_forget.append(&mut self.stale_texture_uris);
        for uri in &to_forget {
            self.uploaded_uris.remove(uri);
        }
        to_forget
    }

    fn drain_all_textures(&mut self) -> Vec<String> {
        let mut to_forget = self.drain_uris_to_forget();
        to_forget.extend(self.uploaded_uris.drain());
        to_forget
    }

    fn clear_all(&mut self) -> Vec<String> {
        self.queue.clear();
        self.last_ready.clear();
        self.slot_gen.clear();
        let mut to_forget = self.cache.clear();
        to_forget.append(&mut self.stale_texture_uris);
        to_forget.extend(self.uploaded_uris.drain());
        to_forget
    }

    fn record_slot_result(&mut self, slot: BlockSlot, result: &DiagramState) {
        let prev = match result {
            DiagramState::Ready { .. } => self.last_ready.insert(slot, result.clone()),
            _ => self.last_ready.remove(&slot),
        };
        if let Some(DiagramState::Ready { uri: old_uri, .. }) = prev {
            let new_uri = match result {
                DiagramState::Ready { uri, .. } => Some(uri.as_str()),
                _ => None,
            };
            if new_uri != Some(old_uri.as_str()) {
                self.stale_texture_uris.push(old_uri);
            }
        }
    }

    fn enqueue(
        &mut self,
        key: CacheKey,
        slot: Option<BlockSlot>,
        priority: u8,
        palette: Palette,
        ctx: Option<egui::Context>,
    ) -> bool {
        if self.in_flight.contains(&key) || self.queue.iter().any(|j| j.key == key) {
            return false;
        }
        let generation = self.next_gen;
        self.next_gen = self.next_gen.wrapping_add(1);

        if let Some(sl) = &slot {
            self.slot_gen.insert(sl.clone(), generation);
            let mut dropped = Vec::new();
            self.queue.retain(|j| {
                let is_stale = j.slot.as_ref() == Some(sl) && j.generation < generation;
                if is_stale {
                    dropped.push(j.key.clone());
                }
                !is_stale
            });
            for k in dropped {
                if !self.in_flight.contains(&k) && !self.queue.iter().any(|j| j.key == k) {
                    self.cache.remove_loading(&k);
                }
            }
        }

        if self.queue.len() >= MAX_QUEUE {
            // Drop the lowest-priority oldest queued job.
            if let Some((drop_idx, _)) = self
                .queue
                .iter()
                .enumerate()
                .min_by_key(|(idx, j)| (j.priority, *idx))
            {
                if let Some(removed) = self.queue.remove(drop_idx) {
                    if !self.in_flight.contains(&removed.key) && !self.queue.iter().any(|j| j.key == removed.key) {
                        self.cache.remove_loading(&removed.key);
                    }
                }
            }
        }

        let job = Job { key: key.clone(), slot, generation, priority, palette, ctx };
        let insert_at = self
            .queue
            .iter()
            .position(|existing| existing.priority < job.priority)
            .unwrap_or(self.queue.len());
        self.queue.insert(insert_at, job);
        self.cache.insert_loading(key);
        true
    }

    fn is_stale_slot(&self, slot: &BlockSlot, generation: u64) -> bool {
        self.slot_gen.get(slot).is_some_and(|&latest| generation < latest)
    }

    fn is_stale(&self, job: &Job) -> bool {
        match &job.slot {
            Some(sl) => self.is_stale_slot(sl, job.generation),
            None => false,
        }
    }

    fn alloc_uri(&mut self) -> String {
        let id = self.next_uri_id;
        self.next_uri_id = self.next_uri_id.wrapping_add(1);
        format!("bytes://mermaid-{id}.svg")
    }
}

struct Engine {
    state: Mutex<QueueState>,
    cv: Condvar,
}

impl Engine {
    fn start() -> &'static Arc<Engine> {
        static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();
        ENGINE.get_or_init(|| {
            let engine = Arc::new(Engine {
                state: Mutex::new(QueueState::new()),
                cv: Condvar::new(),
            });
            for idx in 0..WORKER_COUNT {
                let eng = Arc::clone(&engine);
                let _ = std::thread::Builder::new()
                    .name(format!("kartamd-mermaid-{idx}"))
                    .spawn(move || worker_loop(eng));
            }
            engine
        })
    }
}

fn worker_loop(engine: Arc<Engine>) {
    loop {
        let job = {
            let mut st = engine.state.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(job) = st.queue.pop_front() {
                    if st.is_stale(&job) {
                        if !st.in_flight.contains(&job.key) && !st.queue.iter().any(|j| j.key == job.key) {
                            st.cache.remove_loading(&job.key);
                        }
                        continue;
                    }
                    st.in_flight.insert(job.key.clone());
                    break job;
                }
                st = engine.cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };

        let rendered = render_svg(&job.key.source, &job.palette, job.key.dark);

        let notify_ctx = {
            let mut st = engine.state.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight.remove(&job.key);
            let result = match rendered {
                Ok(svg) => {
                    let uri = st.alloc_uri();
                    let size = parse_svg_dimensions(&svg);
                    DiagramState::Ready { uri, bytes: Arc::from(svg.into_bytes()), size }
                }
                Err(err) => DiagramState::Failed(err),
            };
            if let Some(sl) = job.slot {
                if !st.is_stale_slot(&sl, job.generation) {
                    st.record_slot_result(sl, &result);
                }
            }
            st.cache.complete(job.key, result);
            job.ctx
        };

        if let Some(ctx) = notify_ctx {
            ctx.request_repaint();
        }
    }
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

/// Extracts the intrinsic `[width, height]` of an SVG document from its opening `<svg>` tag.
/// Prefers `viewBox="minX minY width height"`, falling back to numeric `width`/`height` attributes.
pub fn parse_svg_dimensions(svg: &str) -> Option<[f32; 2]> {
    let start = svg.find("<svg")?;
    let after = &svg[start + 4..];
    if !after.bytes().next().is_some_and(|b| b.is_ascii_whitespace() || b == b'>') {
        return None;
    }
    let end = after.find('>')?;
    let tag = &after[..end];

    if let Some(vb) = extract_svg_attr(tag, "viewBox") {
        let mut nums = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok());
        let _min_x = nums.next()?;
        let _min_y = nums.next()?;
        let w = nums.next()?;
        let h = nums.next()?;
        if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
            return Some([w, h]);
        }
    }

    let parse_len = |raw: &str| -> Option<f32> {
        let trimmed = raw.trim();
        if trimmed.ends_with('%') {
            return None;
        }
        let num = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
        let val = num.parse::<f32>().ok()?;
        (val.is_finite() && val > 0.0).then_some(val)
    };
    let w = extract_svg_attr(tag, "width").and_then(parse_len)?;
    let h = extract_svg_attr(tag, "height").and_then(parse_len)?;
    Some([w, h])
}

fn extract_svg_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(pos) = tag[from..].find(name) {
        let idx = from + pos;
        let before_ok = idx == 0 || tag.as_bytes()[idx - 1].is_ascii_whitespace();
        let after_idx = idx + name.len();
        from = after_idx;
        if !before_ok {
            continue;
        }
        let rest = tag[after_idx..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        let mut chars = rest.chars();
        let quote = chars.next()?;
        if quote != '"' && quote != '\'' {
            continue;
        }
        let val_start = rest.len() - chars.as_str().len();
        let val_end = rest[val_start..].find(quote)?;
        return Some(&rest[val_start..val_start + val_end]);
    }
    None
}

/// Maps an inline Mermaid URI (`bytes://mermaid-12.svg`) to a dedicated zoom modal URI
/// (`bytes://mermaid-zoom-12.svg`) so closing the zoom modal frees its texture independently.
pub fn zoom_uri_for(uri: &str) -> String {
    if let Some(rest) = uri.strip_prefix("bytes://mermaid-") {
        format!("bytes://mermaid-zoom-{rest}")
    } else {
        "bytes://mermaid-zoom.svg".to_string()
    }
}

/// Registers `bytes` with `egui` once per URI so inline rendering does not re-upload bytes every frame.
pub fn ensure_bytes_registered(ctx: &egui::Context, uri: &str, bytes: &Arc<[u8]>) {
    let engine = Engine::start();
    let should_register = {
        let mut st = engine.state.lock().unwrap_or_else(|e| e.into_inner());
        st.uploaded_uris.insert(uri.to_string())
    };
    if should_register {
        ctx.include_bytes(uri.to_string(), bytes.clone());
    }
}

/// Releases all uploaded Mermaid GPU/CPU textures while keeping the cheap SVG text cache warm.
pub fn forget_textures(ctx: &egui::Context) {
    let engine = Engine::start();
    let to_forget = {
        let mut st = engine.state.lock().unwrap_or_else(|e| e.into_inner());
        st.drain_all_textures()
    };
    for uri in to_forget {
        ctx.forget_image(&uri);
    }
}

/// Releases all Mermaid GPU/CPU textures and clears queued jobs and cached SVG entries.
pub fn clear_all(ctx: &egui::Context) {
    let engine = Engine::start();
    let to_forget = {
        let mut st = engine.state.lock().unwrap_or_else(|e| e.into_inner());
        st.clear_all()
    };
    for uri in to_forget {
        ctx.forget_image(&uri);
    }
}

/// Renders Mermaid source to an SVG string using the active theme palette.
pub fn render_svg(source: &str, p: &Palette, dark: bool) -> Result<String, String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("Empty Mermaid diagram.".to_string());
    }
    if trimmed.len() > MAX_SOURCE_BYTES {
        return Err(format!("Mermaid diagram exceeds {} KiB limit.", MAX_SOURCE_BYTES / 1024));
    }
    let theme = theme_for(p, dark);
    let layout_cfg = LayoutConfig::default();
    // Use parse_mermaid directly instead of render_with_options (parse_mermaid_strict):
    // mermaid-rs-renderer 0.3's preflight validator rejects valid Mermaid sequence diagrams
    // that mix declared and auto-created participants, extra participant kinds, or ->>+/-->>-
    // activation shorthand.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        mermaid_rs_renderer::parse_mermaid(trimmed).map(|parsed| {
            let layout = mermaid_rs_renderer::compute_layout(&parsed.graph, &theme, &layout_cfg);
            mermaid_rs_renderer::render_svg(&layout, &theme, &layout_cfg)
        })
    }));
    match result {
        Ok(Ok(svg)) => {
            if svg.len() > MAX_SVG_BYTES {
                Err(format!("Rendered Mermaid SVG exceeds {} MiB safety limit.", MAX_SVG_BYTES / (1024 * 1024)))
            } else {
                Ok(svg)
            }
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("Could not render this Mermaid diagram.".to_string()),
    }
}

/// Returns the cached diagram state for `req`, applying edit debounce and scheduling
/// background renders on the fixed worker pool on cache miss.
pub fn render_cached(ctx: &egui::Context, req: RenderRequest<'_>) -> DiagramState {
    let trimmed = req.source.trim();
    if trimmed.is_empty() {
        return DiagramState::Failed("Empty Mermaid diagram.".to_string());
    }
    if trimmed.len() > MAX_SOURCE_BYTES {
        return DiagramState::Failed(format!("Mermaid diagram exceeds {} KiB limit.", MAX_SOURCE_BYTES / 1024));
    }

    let engine = Engine::start();
    let key = CacheKey::new(trimmed, req.palette, req.dark);
    let slot = BlockSlot { note_rel: req.note_rel.to_string(), block_idx: req.block_idx };

    let (result, evicted, wakeup) = {
        let mut st = engine.state.lock().unwrap_or_else(|e| e.into_inner());
        let evicted = st.drain_uris_to_forget();

        if let Some(cached) = st.cache.get(&key) {
            if matches!(cached, DiagramState::Ready { .. }) {
                st.record_slot_result(slot, &cached);
            }
            (cached, evicted, false)
        } else if let Some(edited_at) = req.editing_since {
            let elapsed = edited_at.elapsed();
            if elapsed < EDIT_DEBOUNCE {
                ctx.request_repaint_after(EDIT_DEBOUNCE - elapsed);
                let fallback = st.last_ready.get(&slot).cloned().unwrap_or(DiagramState::Loading);
                (fallback, evicted, false)
            } else {
                let priority = if req.visible { 2 } else { 1 };
                let pushed = st.enqueue(key, Some(slot.clone()), priority, *req.palette, Some(ctx.clone()));
                let fallback = st.last_ready.get(&slot).cloned().unwrap_or(DiagramState::Loading);
                (fallback, evicted, pushed)
            }
        } else {
            let priority = if req.visible { 2 } else { 1 };
            let pushed = st.enqueue(key, Some(slot), priority, *req.palette, Some(ctx.clone()));
            (DiagramState::Loading, evicted, pushed)
        }
    };

    if wakeup {
        engine.cv.notify_one();
    }
    for uri in evicted {
        ctx.forget_image(&uri);
    }
    result
}

/// Prunes unstarted queued jobs and stale debounce fallbacks for notes other than `note_rel`.
pub fn active_note_changed(note_rel: &str) {
    let engine = Engine::start();
    let mut st = engine.state.lock().unwrap_or_else(|e| e.into_inner());
    st.last_ready.retain(|sl, _| sl.note_rel == note_rel);
    st.slot_gen.retain(|sl, _| sl.note_rel == note_rel);
    let mut dropped = Vec::new();
    st.queue.retain(|job| {
        let keep = job.slot.as_ref().is_none_or(|sl| sl.note_rel == note_rel);
        if !keep {
            dropped.push(job.key.clone());
        }
        keep
    });
    for k in dropped {
        if !st.in_flight.contains(&k) && !st.queue.iter().any(|j| j.key == k) {
            st.cache.remove_loading(&k);
        }
    }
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
    fn renders_sequence_with_mixed_declared_and_implicit_participants() {
        let p = ThemeName::Gruvbox.palette(true);
        let mixed = "\
sequenceDiagram
    actor User
    participant App as Main App
    database DB
    User->>App: Submit
    App->>+DialogLoadingComponent: Open
    App->>DB: Save
    DB-->>App: OK
    DialogLoadingComponent-->>-App: Close
";
        let svg_mixed = render_svg(mixed, &p, true).expect("mixed sequence svg");
        assert!(svg_mixed.contains("<svg"));
        assert!(svg_mixed.contains("DialogLoadingComponent"));

        let created = "\
sequenceDiagram
    participant App
    alt a -> b
        create participant DialogLoadingComponent
        App->>DialogLoadingComponent: Show
    end
";
        let svg_created = render_svg(created, &p, true).expect("created participant sequence svg");
        assert!(svg_created.contains("<svg"));
        assert!(svg_created.contains("DialogLoadingComponent"));
    }

    #[test]
    fn handles_empty_or_invalid_gracefully() {
        let p = ThemeName::Gruvbox.palette(true);
        assert!(render_svg("", &p, true).is_err());
        assert!(render_svg("   \n  ", &p, true).is_err());
        assert!(render_svg("@@@ not valid mermaid @@@", &p, true).is_err());
    }

    #[test]
    fn rejects_oversized_mermaid_source() {
        let p = ThemeName::Gruvbox.palette(true);
        let big = "A --> B\n".repeat(MAX_SOURCE_BYTES / 6);
        assert!(big.len() > MAX_SOURCE_BYTES);
        assert!(render_svg(&big, &p, true).is_err());
    }

    #[test]
    fn cache_key_captures_full_palette_and_dark_mode() {
        let p = ThemeName::Gruvbox.palette(true);
        let base = CacheKey::new("flowchart TD\nA-->B", &p, true);

        let mut p_surface = p;
        p_surface.surface = Color32::from_rgb(1, 2, 3);
        assert_ne!(base, CacheKey::new("flowchart TD\nA-->B", &p_surface, true));

        let mut p_blue = p;
        p_blue.blue = Color32::from_rgb(4, 5, 6);
        assert_ne!(base, CacheKey::new("flowchart TD\nA-->B", &p_blue, true));

        assert_ne!(base, CacheKey::new("flowchart TD\nA-->B", &p, false));
        assert_eq!(base, CacheKey::new("flowchart TD\nA-->B", &p, true));
    }

    #[test]
    fn lru_evicts_least_recently_used_and_protects_loading() {
        let p = ThemeName::Gruvbox.palette(true);
        let mut cache = LruCache::new(3, 100);
        let k1 = CacheKey::new("d1", &p, true);
        let k2 = CacheKey::new("d2", &p, true);
        let k3 = CacheKey::new("d3", &p, true);
        let k4 = CacheKey::new("d4", &p, true);
        let k_load = CacheKey::new("loading", &p, true);

        cache.complete(k1.clone(), DiagramState::Ready { uri: "u1".into(), bytes: Arc::from(vec![0u8; 30]), size: None });
        cache.complete(k2.clone(), DiagramState::Ready { uri: "u2".into(), bytes: Arc::from(vec![0u8; 30]), size: None });
        cache.complete(k3.clone(), DiagramState::Ready { uri: "u3".into(), bytes: Arc::from(vec![0u8; 30]), size: None });

        // Touch k1 so k2 becomes least recently used.
        assert!(cache.get(&k1).is_some());
        cache.complete(k4.clone(), DiagramState::Ready { uri: "u4".into(), bytes: Arc::from(vec![0u8; 30]), size: None });

        let evicted = cache.drain_evicted();
        assert_eq!(evicted, vec!["u2"]);
        assert!(cache.contains_uri("u1"));
        assert!(cache.contains_uri("u3"));
        assert!(cache.contains_uri("u4"));

        // Inserting a loading entry forces eviction of the oldest ready entry (u3) while keeping loading.
        cache.insert_loading(k_load.clone());
        let evicted_after = cache.drain_evicted();
        assert_eq!(evicted_after, vec!["u3"]);
        assert!(cache.contains_uri("u1"));
        assert!(cache.contains_uri("u4"));
        assert!(matches!(cache.get(&k_load), Some(DiagramState::Loading)));
    }

    #[test]
    fn parses_svg_dimensions_from_rendered_diagrams() {
        let p = ThemeName::Gruvbox.palette(true);
        let flow = "flowchart TD\n    A[Inicio] --> B{Decisión}\n    B -->|Sí| C[Fin]";
        let svg_flow = render_svg(flow, &p, true).expect("flowchart svg");
        let [w, h] = parse_svg_dimensions(&svg_flow).expect("flowchart dimensions");
        assert!(w > 0.0 && h > 0.0);

        let seq = "sequenceDiagram\n    Alice->>Bob: Hola\n    Bob-->>Alice: Listo";
        let svg_seq = render_svg(seq, &p, true).expect("sequence svg");
        let [sw, sh] = parse_svg_dimensions(&svg_seq).expect("sequence dimensions");
        assert!(sw > 0.0 && sh > 0.0);

        assert_eq!(parse_svg_dimensions(r#"<svg viewBox="0 0 320 240"></svg>"#), Some([320.0, 240.0]));
        assert_eq!(parse_svg_dimensions(r#"<svg viewBox='0, 0, 125.5, 64.25'></svg>"#), Some([125.5, 64.25]));
        assert_eq!(parse_svg_dimensions(r#"<svg width="400px" height="250px"></svg>"#), Some([400.0, 250.0]));
        assert_eq!(parse_svg_dimensions(r#"<svg width="100%" height="200px"></svg>"#), None);
        assert_eq!(parse_svg_dimensions(r#"<svg stroke-width="2" height="100"></svg>"#), None);
        assert_eq!(zoom_uri_for("bytes://mermaid-12.svg"), "bytes://mermaid-zoom-12.svg");
        assert_eq!(zoom_uri_for("other"), "bytes://mermaid-zoom.svg");
    }

    #[test]
    fn forget_textures_preserves_svg_cache_and_clear_all_empties_it() {
        let p = ThemeName::Gruvbox.palette(true);
        let mut qs = QueueState::new();
        let key = CacheKey::new("A-->B", &p, true);
        let uri = "bytes://mermaid-1.svg".to_string();
        qs.cache.complete(
            key.clone(),
            DiagramState::Ready { uri: uri.clone(), bytes: Arc::from(b"<svg/>".to_vec()), size: Some([10.0, 10.0]) },
        );
        qs.uploaded_uris.insert(uri.clone());

        let forgotten = qs.drain_all_textures();
        assert_eq!(forgotten, vec![uri.clone()]);
        assert!(qs.uploaded_uris.is_empty());
        assert!(qs.cache.get(&key).is_some());

        qs.uploaded_uris.insert(uri.clone());
        let cleared = qs.clear_all();
        assert!(cleared.contains(&uri));
        assert!(qs.uploaded_uris.is_empty());
        assert!(qs.cache.get(&key).is_none());
        assert_eq!(qs.cache.total_bytes, 0);
    }

    #[test]
    fn slot_update_queues_superseded_uri_for_eviction() {
        let mut qs = QueueState::new();
        let slot = BlockSlot { note_rel: "a.md".into(), block_idx: 0 };
        let s1 = DiagramState::Ready { uri: "bytes://mermaid-1.svg".into(), bytes: Arc::from(b"<svg/>".to_vec()), size: None };
        let s2 = DiagramState::Ready { uri: "bytes://mermaid-2.svg".into(), bytes: Arc::from(b"<svg/>".to_vec()), size: None };

        qs.record_slot_result(slot.clone(), &s1);
        assert!(qs.stale_texture_uris.is_empty());

        qs.uploaded_uris.insert("bytes://mermaid-1.svg".into());
        qs.record_slot_result(slot, &s2);
        let drained = qs.drain_uris_to_forget();
        assert_eq!(drained, vec!["bytes://mermaid-1.svg"]);
        assert!(!qs.uploaded_uris.contains("bytes://mermaid-1.svg"));
    }

    #[test]
    fn worker_pool_deduplicates_and_discards_stale_slot_jobs() {
        let p = ThemeName::Gruvbox.palette(true);
        let mut qs = QueueState::new();
        let slot = BlockSlot { note_rel: "a.md".into(), block_idx: 1 };

        let k1 = CacheKey::new("A-->B", &p, true);
        assert!(qs.enqueue(k1.clone(), Some(slot.clone()), 2, p, None));
        // Duplicate key should not enqueue a second job.
        assert!(!qs.enqueue(k1.clone(), Some(slot.clone()), 2, p, None));
        assert_eq!(qs.queue.len(), 1);

        // Updating the same slot supersedes the unstarted queued job.
        let k2 = CacheKey::new("A-->C", &p, true);
        assert!(qs.enqueue(k2.clone(), Some(slot), 2, p, None));
        assert_eq!(qs.queue.len(), 1);
        assert_eq!(qs.queue[0].key, k2);
        assert!(qs.cache.get(&k1).is_none());
    }
}

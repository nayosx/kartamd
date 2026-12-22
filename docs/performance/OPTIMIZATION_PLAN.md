# KartaMD — Technical Audit & Optimization Plan

Date: 2026-12-22
Status: **Phase 0 complete — awaiting approval before Phase 1**

## 1. Confirmed Problems (Audit with Exact Locations)

### Critical — Data Integrity & Persistence (Phase 1)
1. **Non-atomic `fs::write` everywhere in vault mutations** — [`core/src/vault.rs:123`](../../core/src/vault.rs#L123), `:244`, `:255`, `:284`, `:340`, `:351`, `:365`, `:495`, `:519`; also [`src/attach.rs:66`](../../src/attach.rs#L66), [`src/git.rs:326`](../../src/git.rs#L326), [`src/app.rs:1462`](../../src/app.rs#L1462).
   - A crash, disk-full condition, or I/O error mid-write can truncate or corrupt the original Markdown file.
   - Note: `src/attach.rs:87` already writes to a `.part` file then renames, showing the pattern exists locally only for images.
2. **Error/retry gap in `save_now()`** — [`src/app.rs:705-726`](../../src/app.rs#L705-L726).
   - On write failure, `n.edited` is unconditionally cleared to `None`, so autosave stops retrying (silent stop until next edit); conversely, `rescan()` / `open()` / `on_close()` call `save_now()` without surfacing or blocking loss when save fails!
   - `save_now()` does **not** verify whether the file on disk was modified externally (different `modified` timestamp or content hash/bytes) before overwriting.
   - Preview tab promotion happens *before* `v.save()` succeeds (`src/app.rs:711-713`).
   - `note_footer` (`src/layout.rs:1021-1022`) displays `"Saving…"` whenever `n.text != n.saved`, even when a save failed.
   - Also check `on_close()` and tab switch / `open_with_mode()`: if `save_now()` fails, switching notes replaces `self.note` and **discards unsaved in-memory edits silently**.
3. **No `fsync` / permission preservation** — `fs::write` does not sync file data or parent directory metadata, nor preserve existing POSIX mode bits when replacing via temp file.

### High — Mermaid Concurrency, Debounce & Cache (Phase 2)
4. **Unbounded thread spawning on every cache miss** — [`src/mermaid.rs:111-125`](../../src/mermaid.rs#L111-L125).
   - Typing in Split view inside a ```` ```mermaid ```` block spawns a new OS thread on every single keystroke. On a 25-node flowchart (~198 ms render), rapid typing piles up concurrent CPU-heavy threads.
5. **No debounce during active editing** — `markdown::mermaid_block` calls `render_cached` every frame during Split view editing.
6. **Full cache wipe (`map.clear()`)** — [`src/mermaid.rs:105-107`](../../src/mermaid.rs#L105-L107).
   - At `MAX_CACHE_ENTRIES = 128`, the entire cache is cleared at once (including recently viewed and in-flight entries), causing sudden mass re-renders.
   - No byte-weight budget for cached SVG payloads.
7. **Incomplete cache key & unnecessary SHA-256** — [`src/mermaid.rs:73-81`](../../src/mermaid.rs#L73-L81).
   - Key hashes only `[p.bg, p.accent, p.text, p.code_bg]`, omitting other palette fields passed into `theme_for()` (`surface`, `muted`, `panel`, `hover`, `border`, `yellow`, `blue`, `green`, `orange`, `purple`, `aqua`, `red`, `gray`).
   - Uses SHA-256 to build a 64-char hex `String` on every frame for every visible Mermaid block.
8. **No input size / complexity guard** — `render_svg()` accepts arbitrarily large Mermaid source strings with no length/node cap.
9. **Stale `egui` texture retention** — `egui_extras` caches rasterized SVGs by `bytes://mermaid-{key}.svg` URI inside `ctx` loaders; evicting an entry from `mermaid.rs`'s map does **not** automatically call `ctx.forget_image(&uri)`.

### High — Vault Indexing & Per-Frame Bottlenecks (Phase 3)
10. **`Vault::all_tags()` called every frame in `editor_ui()`** — [`src/editor.rs:220-226`](../../src/editor.rs#L220-L226).
    - Measured baseline: **1.652 ms/frame** on 1,000 notes and **16.191 ms/frame** on 10,000 notes (entire 60 FPS frame budget!).
    - Also rebuilds `all_note_names: Vec<String>` every frame regardless of whether autocomplete is active.
11. **Full `Vault::rescan()` on every mutation & window focus** — [`core/src/vault.rs:96-108`](../../core/src/vault.rs#L96-L108), [`src/app.rs:747`](../../src/app.rs#L747), `:1846`.
    - Measured baseline: **47.1 ms** (1,000 notes) and **495.9 ms** (10,000 notes) synchronously on the UI thread, re-reading every file from disk and recomputing every `links`, `by_name`, and `lower` entry.
12. **Tag search (`#tag`) scales linearly and re-parses YAML every query** — measured **21.782 ms** on 10,000 notes (vs 0.751 ms for rare text search).
13. **Duplicated full-vault lowercase copy (`Vault::lower`)** — doubles note text RAM (`14.03 MiB → 28.16 MiB` payload on 10,000 notes, `+30.3 MiB` RSS delta).

### Medium — Markdown & Editor Frame Cost (Phase 4)
14. **`markdown::highlight()` runs inside egui's `layouter` closure**, which re-runs on layout invalidations and editor repaints.
15. **`editor_ui()` runs `find_matches(&n.text, q)` and `pictures(...)` every frame** (`src/editor.rs:278-281`).
16. **Preview view re-parses Markdown (`wikilinks_to_md` + `pulldown_cmark::Parser`) and runs `find_matches` per span on every frame** (`src/markdown.rs:416-430`, `:1199`).
17. **No virtualization in Preview view** for very long notes (every block renders its widgets every frame).

### Medium — Maintainability & Code Hygiene (Phase 5)
18. Large monolithic files: `src/app.rs` (2,509 lines), `src/layout.rs` (1,629 lines), `src/markdown.rs` (1,343 lines).
19. Two pre-existing Clippy errors blocking `-D warnings`:
    - `src/reveal.rs:42` (`clippy::needless_return`)
    - `src/sidebar.rs:181` (`clippy::collapsible_if`)
20. `src/dev.rs:29` still reads `SCRAP_SCREENSHOT`/`SCRAP_DEMO` without checking `KARTAMD_SCREENSHOT`/`KARTAMD_DEMO`.

### High — Sync & Updater Security (Phase 6)
21. **Silent missing-checksum bypass in updater** — [`src/update.rs:318-324`](../../src/update.rs#L318-L324).
    - `if let Some(expected) = asset.digest...` skips verification silently when `digest` is `None`.
22. **Unvalidated downloaded asset filename** — [`src/update.rs:271`](../../src/update.rs#L271), `:301`.
    - `dir.join(&asset.name)` does not sanitize path separators or `..` components from the remote JSON payload.
23. **`git::sync` stages `.` inside the vault root** — [`src/git.rs:226`](../../src/git.rs#L226).
    - Safe when the vault root equals the git repo root, but should verify repo root vs vault path and warn/protect against staging unintended parent files or unignored sensitive files (e.g. `.env`, SSH keys, `.DS_Store`).
24. **Note on `git::sync` conflict resolution** — `resolve_conflicts` writes `their_text` via non-atomic `fs::write` (`src/git.rs:326`).

## 2. Potential Problems Pending Verification

- **Idle RAM breakdown (132.25 MiB on `vault-100`):** Measure how much comes from macOS OpenGL/Metal driver + `AppKit`, `egui_extras` SVG/fontdb system font scanning, and embedded `Inter`/`JetBrains Mono`/`Phosphor` fonts. Determine whether < 50 MiB RSS is achievable with `eframe`/`glow` on macOS 26 without altering visuals or dependencies.
- **Pure first-frame startup time:** Instrument opt-in timing (behind env flag) from `main()` start to first completed UI frame.
- **GPU texture leak check:** Verify via `egui` texture stats whether `ctx.forget_image` cleanly drops `resvg` rasterizations when Mermaid cache entries are evicted or notes close.
- **Cross-platform atomic replace edge cases:** Windows `rename` fails when target exists or is briefly locked by AV/indexers (`MoveFileExW` / `ReplaceFileW` or bounded retry; note no external crate needed if using careful platform-specific handling or verifying stdlib `fs::rename` behavior on Windows vs Unix).

## 3. Detailed Phase-by-Phase Plan

**New dependencies planned: NONE** (use Rust `std` only; justify explicitly before adding any crate).

### Phase 1 — Document Integrity & Atomic Persistence
- **Files:** `core/src/vault.rs`, `src/app.rs`, `src/layout.rs`, `src/attach.rs` (helper reuse).
- **Changes:**
  - Add cross-platform atomic file writer (`atomic_write`) in `core/src/vault.rs`: write to unique temp file in same directory → `sync_all()` → preserve existing permissions on Unix → atomic rename/replace (handle Windows replace semantics safely without deleting target first!) → sync parent directory on Unix → best-effort temp cleanup on failure.
  - Reuse `atomic_write` for `Vault::save`, `rename` link rewrites, `move_to` link rewrites, `duplicate`, `copy_to`, `write_trash_origins`.
  - Track disk baseline (`modified` + byte length or quick hash) in `OpenNote` to detect external modifications before overwriting; surface conflict/error clearly without discarding in-memory edits.
  - Update `save_now()` to return `Result<(), ...>` / status: keep `n.edited` with bounded backoff retry (no tight loops), keep dirty state on error, promote preview tab *only* on `Ok(())`, show explicit failed state in `note_footer` (`"Save failed"` instead of `"Saving…"`), and refuse to silently discard dirty edits when switching notes/closing.
  - Add tests: permission-denied dir, write failure recovery, external modification detection, empty doc, Unicode/emoji, LF/CRLF preservation, simulated interrupted temp file cleanup.
- **Acceptance criteria:** Zero non-atomic note writes in `core/src/vault.rs`; failing `save_now()` never loses dirty text; all new + existing tests pass; clippy clean for touched files.

### Phase 2 — Mermaid Engine Optimization
- **Files:** `src/mermaid.rs`, `src/markdown.rs`, `src/editor.rs`, `src/layout.rs`.
- **Changes:**
  - Replace unbounded `std::thread::spawn` with a fixed 2-worker reusable thread pool, bounded queue (e.g. 16 jobs), deduplication by key, priority for active note / visible diagrams, stale-job drop before execution, and generation/version tagging.
  - Add 250 ms debounce during active editing (bypass debounce on freshly opened notes / already-cached diagrams / when `render_mermaid == false`).
  - Replace `HashMap` + `map.clear()` with a deterministic LRU cache bounded by both entry count (e.g. 64) and total byte weight (e.g. 8 MiB), never evicting in-flight keys; call `ctx.forget_image(&uri)` on eviction to release `egui_extras` SVG/texture memory.
  - Replace SHA-256 with a fast collision-checked key (full `(source, dark, all_relevant_palette_colors)` or 128-bit/Fx-free std `SipHash` + exact key equality in cache lookup — zero collision risk!).
  - Guard max Mermaid source length (e.g. 64 KiB) and preserve all existing controls (`Code`, `Diagram`, `Copy`, `Expand`, pan/zoom/fit, themes).
- **Acceptance criteria:** Zero unbounded thread spawns; typing in Split view stays responsive; cache never mass-clears; evictions call `forget_image`; tests for LRU, dedup, size guard, debounce, and invalid input pass.

### Phase 3 — Vault & Search Optimization
- **Files:** `core/src/vault.rs`, `src/editor.rs`, `src/sidebar.rs`, `src/search.rs`, `src/app.rs`.
- **Changes:**
  - Cache `all_tags` and `all_note_names` keyed by `vault.generation` so `editor_ui()` stops running **16.2 ms/frame** on 10,000 notes!
  - Implement incremental `rescan()` comparing `(rel, mtime, len)` so unchanged notes are not re-read or re-indexed on window focus.
  - Maintain a lightweight tag index (inverted map `tag -> Vec<usize>`) built during scan/save so `#tag` search drops from ~22 ms to < 1 ms on 10,000 notes.
  - Benchmark keeping vs dropping `Vault::lower` (evaluate byte-level ASCII case-insensitive fast path or compact lowercasing). Apply only if benchmark proves clear RAM/speed win with zero Unicode regression.
  - Stale-query guard if search moves off-thread; keep filesystem as source of truth and avoid SQLite/external engines.
- **Acceptance criteria:** `editor_ui()` frame overhead on 10,000 notes drops from ~16 ms to < 0.05 ms; incremental `rescan` skips unchanged files; `#tag` search < 2 ms on 10,000 notes; all vault/search tests pass.

### Phase 4 — Markdown & Editor Rendering Optimization
- **Files:** `src/markdown.rs`, `src/editor.rs`, `src/app.rs`.
- **Changes:**
  - Cache editor `find_matches` keyed by `(note_rel, text_rev, query)` instead of recomputing every frame.
  - Cache parsed Preview AST/blocks keyed by `(note_rel, text_rev, render_mermaid)` so Read/Split view stops re-running `wikilinks_to_md` + `pulldown_cmark` every frame.
  - Audit editor `layouter` (`highlight`) caching so unchanged text/theme/size/width avoids unnecessary re-highlighting.
  - Verify zero continuous repaints at idle.
  - Measure real 27 KB large-note highlight & preview parse timings before/after.
- **Acceptance criteria:** Zero redundant parses per frame in Read/Split; Edit/Read/Split cursor & scroll behavior identical; idle CPU stays 0.0%.

### Phase 5 — Controlled Refactoring & Hygiene
- **Files:** `src/app.rs` (split tabs/MRU, persistence/autosave, settings types as clean modules), `src/markdown.rs`, `src/reveal.rs:42`, `src/sidebar.rs:181`, `src/dev.rs`.
- **Changes:**
  - Fix the 2 pre-existing Clippy errors so `cargo clippy --workspace --all-targets -- -D warnings` passes cleanly.
  - Extract cohesive modules only where clear ownership boundaries help (no over-abstraction or trait bloat).
  - Support `KARTAMD_SCREENSHOT` / `KARTAMD_DEMO` in `src/dev.rs` (keeping `SCRAP_*` fallback).
- **Acceptance criteria:** Clean `cargo clippy -D warnings`, all tests green, unchanged UI and behavior.

### Phase 6 — Sync & Updater Security Audit
- **Files:** `src/git.rs`, `src/update.rs`.
- **Changes:**
  - Require SHA-256 `digest` in `update::download` (reject missing checksum instead of silently succeeding).
  - Sanitize `asset.name` (reject path separators / `..` / empty names) before joining with download dir.
  - Use `atomic_write` for `git::resolve_conflicts`.
  - Verify `git::sync` scopes cleanly when vault is inside a larger repo and respects `.gitignore` (warn/exclude common sensitive files only where safe without breaking user workflows).
  - Add unit tests for missing checksum rejection, bad asset filename rejection, and safe conflict write.
- **Acceptance criteria:** All security checks tested; final release build + full validation suite + `RESULTS.md` comparison against baseline.

## 4. Regression Risks

| Risk | Mitigation |
| --- | --- |
| Atomic rename fails on Windows when target exists | Use platform-tested atomic replace (no delete-before-rename); validate Windows CI job |
| External-edit check triggers false positives on coarse FS timestamps | Compare both `mtime` and file content/size baseline |
| `ctx.forget_image` called while Zoom modal holds the same URI | Track active URI / keep `Arc<[u8]>` or pin active modal URI from eviction |
| Incremental `rescan` misses same-second edits | Compare `(mtime, len)` and force re-read when either differs; keep manual `Reload from disk` full rescan |
| Preview AST cache staleness | Include content revision, theme/font/width/mermaid flag in cache key |

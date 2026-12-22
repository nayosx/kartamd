# KartaMD — Optimization Progress Log

## Phase 0 — Technical Audit & Reproducible Baseline (2026-12-22)

- **Status:** Complete. Zero production source files (`src/`, `core/`, `Cargo.toml`, `android/`) modified.
- **Files created:**
  - [`scripts/gen-bench-vault.py`](../../scripts/gen-bench-vault.py) — deterministic generator for 100 / 1,000 / 10,000 note benchmark vaults (seed `42`, stdlib only).
  - [`docs/performance/BASELINE.md`](BASELINE.md) — exact host specs, dataset specs, GUI RSS/CPU/thread metrics, microbenchmarks, validation baseline, and gap analysis.
  - [`docs/performance/OPTIMIZATION_PLAN.md`](OPTIMIZATION_PLAN.md) — confirmed issues with file:line locations, pending checks, detailed Phase 1–6 plan, regression risks, and acceptance criteria.
  - [`docs/performance/RESULTS.md`](RESULTS.md) — longitudinal comparison table seeded with Phase 0 baseline.
  - [`docs/performance/PROGRESS.md`](PROGRESS.md) — this log.
- **Key findings:**
  - `Vault::all_tags()` takes **16.191 ms** on 10,000 notes (1.652 ms on 1,000) and runs **every frame** in `src/editor.rs:223`.
  - `Vault::rescan()` takes **495.94 ms** synchronously on 10,000 notes (`Vault::open` **1,103.54 ms**, +30.3 MiB RSS).
  - `#mermaid` tag search takes **21.782 ms** on 10,000 notes due to per-note YAML re-parsing.
  - `core/src/vault.rs` uses non-atomic `fs::write` across all write paths; `save_now()` clears `n.edited` on failure, does not detect external modifications, and silently discards dirty edits if switching notes after a failed save.
  - `src/mermaid.rs` spawns an unbounded OS thread per cache miss, has no debounce, clears the entire cache at 128 entries, omits palette fields from cache key, and does not call `ctx.forget_image` on eviction.
  - `src/update.rs` skips SHA-256 verification silently if `asset.digest` is absent and joins `asset.name` unsanitized.
  - GUI idle CPU is already **0.0%** across all vault sizes; idle RSS is **132.25 MiB** (`vault-100`), **139.31 MiB** (`vault-1000`), and **188.70 MiB** (`vault-10000`).
- **Technical decisions:**
  - No new dependencies planned (Rust stdlib only).
  - Kept `scrap-core` untouched for Android compatibility.
  - Benchmarks ran via an isolated scratch crate using KartaMD's exact `Cargo.lock` so production code stayed clean during Phase 0.
- **Tests / checks executed:**
  - `python3 scripts/gen-bench-vault.py /tmp/kartamd-bench` — OK
  - Scratch release microbenchmark crate (`bench_baseline`) — OK
  - Live GUI RSS/CPU/thread sampling (`vault-100`, `1000`, `10000`, isolated `KARTAMD_CONFIG_DIR`) — OK
  - `cargo fmt --all -- --check` — pre-existing diffs in `android/rust/src/lib.rs`
  - `cargo clippy --workspace --all-targets -- -D warnings` — 2 pre-existing errors (`src/reveal.rs:42`, `src/sidebar.rs:181`)
  - `cargo test --workspace` — 61 passed (earlier run on same commit)
- **Pending risks:**
  - Idle RSS target (< 50 MiB) is significantly below current macOS OpenGL/Glow baseline (132 MiB); needs memory breakdown in Phase 2/4 before committing to unrealistic cuts.
  - Pure first-frame startup latency (without 45 settle frames) not yet instrumented.
  - Largest-note `pulldown_cmark` / `markdown::highlight` timing should be captured accurately in Phase 4.
- **Next task:** Await user approval of Phase 0 deliverable, then execute **Phase 1 — Document Integrity & Atomic Persistence**.

## Phase 1 — Document Integrity & Atomic Persistence (2026-12-22)

- **Status:** Complete. Zero new dependencies added. `android/` untouched (`Vault::save` signature preserved).
- **Files modified:**
  - [`core/src/vault.rs`](../../core/src/vault.rs) — added cross-platform `atomic_write` (same-dir hidden temp file `.kartamd-tmp-*`, `write_all` + `flush` + `sync_all`, permission preservation, readonly/dir refusal, POSIX `rename` + dir fsync / Win32 `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`, RAII cleanup guard), `DiskStamp` (FNV-1a 64-bit hash + len + mtime), `SaveError`, `read_with_stamp`, `save_checked`; replaced all `fs::write` calls in `vault.rs`.
  - [`src/app.rs`](../../src/app.rs) — extended `OpenNote` with `disk_stamp`, `save_error`, `external_conflict`, `retry_after`, `retry_count`; `save_now()` returns `bool`, only promotes `preview_tab` and marks `saved`/`unsynced` on success, preserves dirty buffer on error, bounded retry backoff (`2s`, `4s`, `8s`, max 3 attempts), guards tab switch/close/repo switch/window close against silent loss, added `Dialog::ExternalConflict` + `SaveForceOverwrite` / `SaveConflictCopy` / `ReloadFromDisk`, atomic `export`.
  - [`src/dialogs.rs`](../../src/dialogs.rs) — added `Dialog::ExternalConflict` UI (*Save copy*, *Reload from disk*, *Overwrite disk*, *Cancel*).
  - [`src/layout.rs`](../../src/layout.rs) — `note_footer` displays red `Save failed` (hover tooltip + click to retry) instead of stuck `Saving…` when a write fails.
  - [`src/attach.rs`](../../src/attach.rs) — atomic write for imported GIF files.
  - [`src/git.rs`](../../src/git.rs) — atomic write for conflict copy and `.gitignore` creation.
  - [`src/dev.rs`](../../src/dev.rs) — wrapped `self.save_now()` match arm in block.
- **Tests added (8 new tests, 69 total passing):**
  - `core/src/vault.rs`: `atomic_write_leaves_no_temp_files_and_preserves_unicode_and_empty`, `atomic_write_preserves_permissions_and_rejects_readonly_file`, `atomic_write_fails_cleanly_in_readonly_directory`, `atomic_write_fails_cleanly_on_invalid_or_directory_target`, `save_checked_detects_external_modifications_including_same_length`, `vault_ignores_interrupted_temp_files_and_preserves_lf_crlf`.
  - `src/app.rs`: `save_retry_backoff_is_bounded`, `normalize_preserves_lf_and_crlf_roundtrip`.
- **Checks executed:**
  - `cargo check --workspace` — PASS (0 warnings).
  - `cargo test --workspace` — **69 passed** (6 suites).
  - `cargo clippy --workspace --all-targets -- -D warnings` — 0 new warnings (only the 2 pre-existing errors in `src/reveal.rs:42` and `src/sidebar.rs:181` remain for Phase 5).
  - `cargo build --release && ./scripts/install-macos.sh` — pending / executed below.
- **Pending risks:**
  - Windows `MoveFileExW` path is compile-gated behind `#[cfg(windows)]` — verify on GitHub Actions Windows job when pushed.
- **Next task:** Await confirmation to proceed to **Phase 2 — Mermaid Engine Optimization**.

## Phase 2 — Mermaid Engine Optimization (2026-12-22)

- **Status:** Complete. Zero new dependencies added. All Mermaid controls (`Code`, `Diagram`, `Copy`, `Expand`, pan/zoom/fit, themes) preserved.
- **Files modified:**
  - [`src/mermaid.rs`](../../src/mermaid.rs) — replaced unbounded thread spawn with a fixed 2-worker reusable thread pool (`kartamd-mermaid-0`, `kartamd-mermaid-1`), bounded priority queue (`MAX_QUEUE = 16`), deduplication by key, stale slot job superseding before execution, edit debounce (`EDIT_DEBOUNCE = 250 ms` with last-ready fallback to prevent flicker), exact collision-free `CacheKey` covering all 17 palette colors + `dark` mode (removed SHA-256 hashing per frame), byte- and count-bounded LRU cache (`MAX_CACHE_ENTRIES = 64`, `MAX_CACHE_BYTES = 8 MiB`) protecting `Loading` and pinned zoom URIs, `ctx.forget_image(&uri)` on eviction/unpin, `MAX_SOURCE_BYTES = 64 KiB` and `MAX_SVG_BYTES = 2 MiB` guards, and `active_note_changed()` pruning.
  - [`src/markdown.rs`](../../src/markdown.rs) — added `editing_since: Option<Instant>` to `PreviewOptions`; passes `RenderRequest` with `note_rel`, `block_idx`, and `ui.is_rect_visible(...)` priority flag to `mermaid::render_cached`.
  - [`src/editor.rs`](../../src/editor.rs) — passes `editing_since: n.edited` in `preview_ui`.
  - [`src/layout.rs`](../../src/layout.rs) — pins expanded Mermaid zoom URI (`pin_zoom_uri(ctx, Some(uri))`) and releases on close (`pin_zoom_uri(ctx, None)`).
  - [`src/app.rs`](../../src/app.rs) — calls `crate::mermaid::active_note_changed(rel)` on note switch.
- **Tests added (4 new tests, 73 total passing):**
  - `rejects_oversized_mermaid_source`, `cache_key_captures_full_palette_and_dark_mode`, `lru_evicts_least_recently_used_and_protects_loading_and_pinned`, `worker_pool_deduplicates_and_discards_stale_slot_jobs`.
- **Checks executed:**
  - `cargo check --workspace` — PASS (0 warnings).
  - `cargo test --workspace` — **73 passed** (6 suites, 4.04 s).
  - `cargo clippy --workspace --all-targets -- -D warnings` — 0 new warnings (only 2 pre-existing in `src/reveal.rs:42` and `src/sidebar.rs:181`).
  - `./scripts/install-macos.sh` — PASS (`16,426,336 B`, `xattr: OK`).
- **Pending risks:**
  - A pathological SVG could still block one of the 2 worker threads inside `mermaid-rs-renderer`, though the UI thread stays responsive and the other worker remains free.
- **Next task:** Await confirmation to proceed to **Phase 3 — Vault & Search Optimization** (caching `all_tags()` per `vault.generation`, incremental `rescan()`, inverted tag index, and evaluating `Vault::lower`).

## Phase 3 — Vault & Search Optimization (2026-12-22)

- **Status:** Complete. Zero new dependencies added. `android/` untouched (public `scrap-core` API preserved).
- **Files modified:**
  - [`core/src/vault.rs`](../../core/src/vault.rs) — removed full lowercased content duplicate (`lower` → `name_lower`), added O(1) `by_rel`, cached `Note::tags` + `Note::size`, added inverted hierarchical tag index (`by_tag`, `tag_counts`, `notes_with_tag`, `all_tags_slice`), implemented incremental `rescan()` reusing unchanged `(mtime, size)` notes (`full_rescan()` forces reload), added zero-allocation ASCII case-insensitive search (`find_ascii_ignore_case`) keeping full Unicode path for non-ASCII queries, and skipped tag-index rebuild on `save_checked` when note tags are unchanged.
  - [`src/editor.rs`](../../src/editor.rs) — removed unconditional per-frame `all_note_names` + `v.all_tags()` snapshot; autocomplete now lazily reads `&v.notes` / `v.all_tags_slice()` only when triggered.
  - [`src/sidebar.rs`](../../src/sidebar.rs) — expanded tags tab uses O(1) `v.notes_with_tag(&tag)` instead of scanning all notes per frame.
  - [`src/search.rs`](../../src/search.rs) — cached `results(v, &st.query)` on `(query, vault.generation)` to avoid re-running search on arrow/hover frames.
  - [`src/app.rs`](../../src/app.rs) & [`src/dev.rs`](../../src/dev.rs) — added `SearchState::with_query`, wired explicit menu `Action::Rescan` to `full_rescan()`.
- **Measured gains vs Phase 0 baseline:**
  - `Vault::all_tags()` (`vault-10000`): `16.191 ms` → **`0.001 ms`** (~16,000× faster)
  - `Vault::rescan()` (`vault-10000`): `495.942 ms` → **`33.673 ms`** (14.7× faster); `vault-1000`: `47.148 ms` → **`3.878 ms`** (12.2× faster)
  - `Search '#mermaid'` (`vault-10000`): `21.782 ms` → **`4.089 ms`** (5.3× faster); `vault-1000`: `2.394 ms` → **`0.482 ms`** (5.0× faster)
  - GUI idle RSS (`vault-10000`): `188.70 MiB` → **`158.56 MiB`** (−30.14 MiB / −16%)
  - GUI idle RSS (`vault-1000`): `139.31 MiB` → **`133.58 MiB`** (−5.73 MiB)
  - GUI startup CPU time (`vault-10000` `@1.5s`): `1.18 s` → **`0.72 s`** (−39%)
  - Trade-off: rare ASCII full-vault scan `'zephyr_unique_42'` without `lower`: `0.102 ms` → `0.633 ms` (`vault-1000`, well under 100 ms target) and `0.751 ms` → `6.249 ms` (`vault-10000`) in exchange for eliminating the duplicated content buffer.
- **Tests added (3 new tests, 76 total passing):**
  - `incremental_rescan_reuses_unchanged_and_picks_up_edits`, `inverted_tag_index_supports_hierarchy_and_unicode`, `ascii_and_unicode_search_without_lower_copy`.
- **Checks executed:**
  - `cargo check --workspace` — PASS (0 warnings).
  - `cargo test --workspace` — **76 passed** (6 suites, 4.09 s).
  - `cargo clippy -p scrap-core --all-targets -- -D warnings` — **No issues found**.
  - `./scripts/install-macos.sh` — PASS (`16,442,880 B`).
- **Next task:** Await confirmation to proceed to **Phase 4 — Markdown & Editor Rendering Optimization**.

## Phase 4 — Markdown & Editor Rendering Optimization (2026-12-22)

- **Status:** Complete. Zero new dependencies added. Edit/Read/Split behavior, cursor/scroll, themes, find highlighting, and outline jumps preserved.
- **Files modified:**
  - [`src/markdown.rs`](../../src/markdown.rs) — zero-allocation `is_rule()` loop; replaced per-frame `Renderer` parsing with single-active-document `PreviewCache` (`parse_preview_blocks()` run once per content change, per-block `syntax::highlight_code` `LayoutJob` cache keyed by `(theme, dark, font_size)`, per-vault-generation resolved local image path cache); skipped `find_matches()` when `find_query` is empty; preserved semantic `color_name` resolution across theme switches.
  - [`src/editor.rs`](../../src/editor.rs) — added single-entry `EditorLayoutCache` (`Arc<egui::Galley>`) keyed by `(rel, dark, theme, font_size, wrap, wrap_width, ppp, find_query, find_active, pic_sig)` + exact text check; shared cached `FindState::matches()` between `find_bar` and `editor_ui`; removed unused `find_info`; called `n.touch()` on every edit path.
  - [`src/app.rs`](../../src/app.rs) — added `OpenNote::rev`, `touch()`, and cached `NoteDerived` (`words`, `chars`, `pinned`, `color`, `tags`, `props`, `headings`, deduped `links`); added `FindState::matches()` cache; stored `editor_layout` and `preview_cache` on `App` (cleared on `open_vault`).
  - [`src/layout.rs`](../../src/layout.rs) — `note_background`, `note_bar`, `note_footer`, and `find_bar` read cached `NoteDerived` / `FindState::matches()`.
  - [`src/pages.rs`](../../src/pages.rs) — `links_ui` reads cached `NoteDerived` (`headings` and `links`); fixed 2 `clippy::needless_borrow` warnings (`&link` → `link`).
- **Tests added (3 new tests, 79 total passing):**
  - `is_rule_matches_without_allocating`, `preview_cache_parses_all_blocks_and_reuses_on_same_source`, `preview_and_highlight_large_document_consistency` (>25 KB document, 151 headings).
- **GUI measurements after Phase 4:**
  - `vault-100`: `133.56 MiB` idle, `0.0%` CPU, 4 threads.
  - `vault-1000`: `134.22 MiB` idle, `0.0%` CPU, 4 threads.
  - `vault-10000`: `159.70 MiB` idle, `0.0%` CPU, 6 threads.
  - Headless settle (45 frames + screenshot, `vault-100`): `819.1 ms`.
- **Checks executed:**
  - `cargo check --workspace` — PASS (0 warnings).
  - `cargo test --workspace` — **79 passed** (6 suites, 4.03 s).
  - `cargo clippy --workspace --all-targets -- -D warnings` — 0 new warnings after fixing `src/pages.rs` `&link` (only 2 pre-existing in `src/reveal.rs:42` and `src/sidebar.rs:181` remain for Phase 5).
  - `./scripts/install-macos.sh` — PASS (`16,459,424 B`, `xattr: OK`).
- **Notable observation (pre-existing macOS 26 / AppKit upstream issue):**
  - Intermittent `NSRangeException` (`_NSTouchBarFinderObservation` on `<WinitView>`) occurred once on off-screen headless teardown (`SCRAP_SCREENSHOT` exit) after the screenshot was already written; runs 2 and 3 exited `0`. Tracked as an upstream `winit`/macOS 26 teardown quirk, unrelated to Markdown caching.
- **Next task:** Await confirmation to proceed to **Phase 5 — Controlled Refactoring & Clippy Hygiene**.

## Phase 5 — Controlled Refactoring & Clippy Hygiene (2026-12-22)

- **Status:** Complete. Zero new dependencies added. Zero UI or behavior changes. `android/` untouched.
- **Files created:**
  - [`src/settings.rs`](../../src/settings.rs) (291 lines) — extracted persistent config enums/structs (`View`, `ThemeChoice`, `OpenIn`, `Sort`, `RightTab`, `SidebarTab`, `SettingsTab`, `NoteMenuItems`, `FolderMenuItems`, `VaultMenuItems`, `MenuConfig`, `Repo`, `Settings` + `Default` impls) and 2 settings unit tests.
  - [`src/tabs.rs`](../../src/tabs.rs) (202 lines) — extracted `TabSwitcher`, tab/MRU/closed-tab helpers (`open_tab`, `push_closed_tab`, `touch_mru`, `ordered_mru_tabs`, `move_tab`, `remove_tab`, `relocate_tabs`), and 3 tab unit tests.
  - [`src/persistence.rs`](../../src/persistence.rs) (226 lines) — extracted `impl App` persistence methods (`save_now`, `save_now_inner`, `save_conflict_copy`, `reload_from_disk`, `reload_current`), `normalize`, `retry_delay`, and 2 persistence unit tests. Added `n.touch()` after clean reload in `save_conflict_copy` so `NoteDerived` cannot go stale.
- **Files modified:**
  - [`src/lib.rs`](../../src/lib.rs) — registered `persistence`, `settings`, and `tabs`.
  - [`src/app.rs`](../../src/app.rs) — reduced from **2,822 lines** to **2,150 lines** (−672 lines); re-exported `settings` and `tabs` items to keep existing module imports unchanged; dropped unused `serde` import and unused `VaultMenuItems` re-export.
  - [`src/reveal.rs`](../../src/reveal.rs) — removed unneeded `return` statements in `open_terminal` (`#[cfg(target_os = "macos")]` and `#[cfg(windows)]`) to fix `clippy::needless_return`.
  - [`src/sidebar.rs`](../../src/sidebar.rs) — collapsed nested `if` on tag click to fix `clippy::collapsible_if`.
  - [`src/dev.rs`](../../src/dev.rs) — reads `KARTAMD_SCREENSHOT` / `KARTAMD_DEMO` with fallback to legacy `SCRAP_SCREENSHOT` / `SCRAP_DEMO`.
- **Checks executed:**
  - `cargo check --workspace` — PASS (0 warnings).
  - `cargo clippy --workspace --all-targets -- -D warnings` — **PASS (0 errors, 0 warnings)**.
  - `cargo test --workspace` — **79 passed** (6 suites, 4.04 s).
  - `cargo build --release && ./scripts/install-macos.sh` — PASS (`16,459,424 B`, 15.70 MiB, `xattr` empty).
  - `git status -s` — `android/` untouched.
- **Pending risks:**
  - Windows `open_terminal` cfg-gated expression changed only by removing `return` — verify on GitHub Actions Windows job when pushed.
- **Next task:** Await confirmation to proceed to **Phase 6 — Sync & Updater Security Audit + Final Validation**.

## Phase 6 — Sync & Updater Security Audit + Final Validation (2026-12-22)

- **Status:** Complete. All optimization phases (0–6) finished. Zero new dependencies added. `android/` untouched.
- **Files modified:**
  - [`src/git.rs`](../../src/git.rs) — added `is_vault_repo_root()` (canonicalized `git rev-parse --show-toplevel` equality check) used in both `status()` and `sync()` so nested folders inside a parent git repo cannot stage/commit unrelated files; refused `sync()` when `MERGE_HEAD` is already present; excluded `.kartamd-tmp-*` and `**/.kartamd-tmp-*` in `git add -A` pathspec and scoped `diff --cached --name-only` to `.`; expanded default `.gitignore` template (`.trash/`, `.kartamd-tmp-*`, `.DS_Store`, `Thumbs.db`, `.env`, `.env.*`, `*.pem`, `*.key`).
  - [`src/update.rs`](../../src/update.rs) — enforced mandatory 64-hex `sha256:` digest (`parse_sha256_digest`, `verify_sha256_file`, never silently skipping missing checksums and always deleting unverified/corrupt files); added `sanitize_asset_name()` rejecting empty, hidden, traversal, separator, colon, and NUL filenames before `dir.join(...)`; added `validate_download_url()` enforcing `https://` with no whitespace/control characters; staged downloads to `.part` before verifying and atomically renaming into place.
- **Tests added (7 new tests, 86 total passing):**
  - `src/git.rs`: `nested_folder_inside_parent_repo_is_not_treated_as_vault_repo`, `sync_respects_gitignore_and_excludes_atomic_temp_files`, `sync_refuses_when_merge_already_in_progress`.
  - `src/update.rs`: `rejects_missing_or_malformed_sha256_digest`, `verify_sha256_file_accepts_valid_and_deletes_corrupt`, `sanitizes_asset_names_against_path_traversal`, `validates_https_download_urls`.
- **Final validation executed:**
  - `cargo check --workspace` — PASS (0 warnings).
  - `cargo clippy --workspace --all-targets -- -D warnings` — **PASS (0 errors, 0 warnings)**.
  - `cargo test --workspace` — **86 passed** (6 suites, 4.09 s).
  - `cargo build --release && ./scripts/install-macos.sh` — PASS (`16,459,440 B` / 15.70 MiB, `xattr` empty, installed to `/Users/gg21667/apps/KartaMD.app`).
  - `bench_baseline` (offline release) — `Vault::all_tags()` `0.001 ms` (10k), `Vault::rescan()` `39.18 ms` (10k), `Search '#mermaid'` `4.20 ms` (10k).
  - `measure_gui.sh` (live macOS GUI) — `vault-100`: `131.84 MiB` / `0.0%` CPU / 4 threads; `vault-1000`: `133.61 MiB` / `0.0%` CPU / 4 threads; `vault-10000`: `158.73 MiB` (−29.97 MiB vs baseline) / 4 threads; headless settle (45 frames + screenshot): `824.8 ms`.
  - `git status -s` — `android/` untouched.
- **Pending items / cross-platform notes:**
  - Verify `#[cfg(windows)]` paths (`core/src/vault.rs` `MoveFileExW`, `src/reveal.rs` `open_terminal`) on the GitHub Actions Windows runner after pushing.
  - Pre-existing `cargo fmt --all -- --check` diffs in untouched `android/rust/src/lib.rs` remain untouched by policy.
- **Next task:** Review `git diff` / `git status` and commit/push Phases 0–6 to `https://github.com/nayosx/kartamd` when approved by the user.





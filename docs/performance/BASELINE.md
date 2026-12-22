# KartaMD — Baseline Performance Measurements (Phase 0)

Date: 2026-12-22
Commit: `02ef3d5` (`main`)

## 1. Test Environment

| Property | Value |
| --- | --- |
| OS | macOS 26.5.2 (Build `25F84`) |
| CPU | Apple M2 (8 cores) |
| RAM | 16 GiB (`17,179,869,184` bytes) |
| Toolchain | `rustc 1.100.1` (`20ddd0171`), `cargo 1.100.1` |
| Release profile | `lto = true`, `codegen-units = 1`, `strip = true` |
| GUI backend | `eframe` / `egui` `0.36` + OpenGL (`glow`) |
| Mermaid renderer | `mermaid-rs-renderer 0.3` + `egui_extras` (`svg_text` / `resvg`) |
| Codebase size | 13,359 lines across `src/*.rs` and `core/src/*.rs` |

## 2. Binary & Bundle Size

| Artifact | Exact Size | Human Size |
| --- | ---: | ---: |
| `target/release/kartamd` | 16,327,184 bytes | 15.57 MiB (`16M`) |
| `/Users/gg21667/apps/KartaMD.app/Contents/MacOS/kartamd` (ad-hoc signed) | 16,250,384 bytes | 15.50 MiB |
| `/Users/gg21667/apps/KartaMD.app` (full bundle incl. icon) | — | 17 MiB (`du -sh`) |

## 3. Reproducible Benchmark Datasets

Generated via [`scripts/gen-bench-vault.py`](../../scripts/gen-bench-vault.py) (fixed PRNG seed `42`, stdlib only) into `/tmp/kartamd-bench/`:

```sh
python3 scripts/gen-bench-vault.py /tmp/kartamd-bench
```

| Dataset | Notes | Raw Markdown Bytes | Total Disk Size | Features Included |
| --- | ---: | ---: | ---: | --- |
| `vault-100` | 100 | 173,856 B (0.17 MiB) | 624 KiB | 10 folders, YAML front matter (incl. UTF-8 tags `#gestión`/`#área`), `[[wikilinks]]`, tables, Rust code blocks, 2 PNGs in `.attachments/` (~10% notes), Mermaid (~15% notes), ~27 KB large notes |
| `vault-1000` | 1,000 | 1,469,867 B (1.40 MiB) | 4.3 MiB | Same composition scaled to 1,000 notes |
| `vault-10000` | 10,000 | 14,711,154 B (14.03 MiB) | 42 MiB | Same composition scaled to 10,000 notes |

## 4. GUI Process Measurements (`target/release/kartamd`)

Each run used an isolated `KARTAMD_CONFIG_DIR` (`/tmp/kartamd-bench/cfg-<n>`) so personal settings were untouched. Measured via `ps -o rss=,%cpu=,time= -p $PID` and `ps -M -p $PID`.

| Dataset | Sample | RSS (KiB / MiB) | CPU % | Cum. CPU Time | OS Threads |
| --- | --- | ---: | ---: | ---: | ---: |
| `vault-100` | `@1.5s` (startup) | 135,552 KiB (132.38 MiB) | 16.8% | `0:00.25` | 6 |
| `vault-100` | `@8.0s` (idle) | 135,424 KiB (132.25 MiB) | 0.0% | `0:00.25` | 4 |
| `vault-100` | `@14.0s` (idle) | 135,424 KiB (132.25 MiB) | 0.0% | `0:00.25` | 4 |
| `vault-1000` | `@1.5s` (startup) | 142,672 KiB (139.33 MiB) | 1.1% | `0:00.31` | 7 |
| `vault-1000` | `@8.0s` (idle) | 142,624 KiB (139.28 MiB) | 0.0% | `0:00.31` | 6 |
| `vault-1000` | `@14.0s` (idle) | 142,656 KiB (139.31 MiB) | 0.0% | `0:00.35` | 6 |
| `vault-10000` | `@1.5s` (startup) | 193,696 KiB (189.16 MiB) | 84.6% | `0:01.18` | 6 |
| `vault-10000` | `@8.0s` (idle) | 193,568 KiB (189.03 MiB) | 0.0% | `0:01.18` | 4 |
| `vault-10000` | `@14.0s` (idle) | 193,232 KiB (188.70 MiB) | 0.0% | `0:01.18` | 4 |

### Startup & Multi-Document Behavior

| Scenario | Measurement |
| --- | ---: |
| Headless run (`vault-100`, open Mermaid+image note `Note-00000.md`, Split view, 45 settle frames + PNG screenshot) | **826.4 ms** wall time (includes 45 rendered frames + PNG write; pure first-frame startup not yet instrumented separately) |
| Opening 17 notes sequentially in `vault-100` (Split/Read, incl. Mermaid + images) | Mid-run RSS **150,080 KiB (146.56 MiB)** (+14.31 MiB above `vault-100` idle) |

> Note: Pure window-creation-to-first-frame time is not yet instrumented in `src/main.rs`. It will be measured precisely when adding lightweight opt-in startup timing if needed during optimization.

## 5. Core & Mermaid Microbenchmarks (Isolated Release Crate)

Measured via an isolated scratch crate depending on `scrap-core` (path), `mermaid-rs-renderer 0.3`, and `pulldown-cmark 0.12` using the exact `Cargo.lock` versions (`--release --offline`). Note: `kartamd::mermaid` and `kartamd::markdown` are private modules in `src/lib.rs`, so `highlight` and `headings` timings are pending exposure in Phase 4/5 or internal benchmarks.

### Vault Indexing, Memory Payload & Search

| Operation | `vault-100` | `vault-1000` | `vault-10000` |
| --- | ---: | ---: | ---: |
| `Vault::open` (wall time) | 15.216 ms | 210.164 ms | **1,103.538 ms** |
| `Vault::open` RSS delta | +912 KiB | +3,232 KiB | **+31,040 KiB** (30.31 MiB) |
| `Vault::rescan` (median of 3) | 9.156 ms | 47.148 ms | **495.942 ms** |
| `notes.content` payload | 173,856 B (0.17 MiB) | 1,469,867 B (1.40 MiB) | 14,711,154 B (14.03 MiB) |
| `notes.{rel, name, links}` payload | 6,740 B | 56,770 B | 672,020 B |
| `lower` copy estimate (`name` + `content` lowercased) | 174,856 B (0.17 MiB) | 1,479,867 B (1.41 MiB) | 14,811,154 B (14.13 MiB) |
| Search `'architecture'` (limit 80, 80 hits) | 0.269 ms | 0.260 ms | 0.298 ms |
| Search `'zephyr_unique_42'` (limit 80, 1 hit) | 0.017 ms | 0.102 ms | 0.751 ms |
| Search `'#mermaid'` (limit 50) | 0.372 ms (26 hits) | 2.394 ms (50 hits) | **21.782 ms** (50 hits) |
| Fuzzy filename scan `'note042'` | 0.029 ms | 0.225 ms | 2.089 ms |
| `Vault::all_tags()` *(called every frame in `editor_ui`!)* | 0.233 ms | **1.652 ms** | **16.191 ms** |
| `Vault::backlinks(0)` | 0.025 ms | 0.168 ms | 2.134 ms |
| `pulldown_cmark` parse (typical ~1.1 KB note) | 0.003 ms | 0.002 ms | 0.002 ms |

> Note on `pulldown_cmark` large-doc timing: `v.notes[0]` in the sorted tree resided in `archive/notes/` (~1 KB), not the 27 KB `projects/backend/Note-00000.md`. Large-doc `pulldown_cmark` + `markdown::highlight` measurements will be added in Phase 4.

### Mermaid SVG Rendering (`mermaid-rs-renderer 0.3`)

| Diagram | Light Median | Light SVG | Dark Median | Dark SVG |
| --- | ---: | ---: | ---: | ---: |
| Flowchart (simple, 6 nodes) | 36.468 ms | 7,316 B | 27.659 ms | 6,908 B |
| Sequence diagram (3 participants) | 0.258 ms | 8,186 B | 0.300 ms | 7,925 B |
| Flowchart (complex, 25 nodes) | **191.884 ms** | 23,157 B | **197.711 ms** | 22,681 B |

Rendering 25 distinct Mermaid SVGs sequentially produced `69,545 B` (`67.92 KiB`) of SVG text; RSS moved `85,056 → 85,152 → 85,152 KiB` after drop (allocator retained pages, negligible SVG text size).

## 6. Validation Baseline

| Command | Result | Notes |
| --- | --- | --- |
| `cargo test --workspace` | **PASS** (61 passed, 6 suites, 3.73 s) | Includes desktop + `scrap-core` tests |
| `cargo fmt --all -- --check` | **DIFF** | Pre-existing formatting diffs in untouched `android/rust/src/lib.rs` (and possibly others) |
| `cargo clippy --workspace --all-targets -- -D warnings` | **FAIL (2 errors)** | Pre-existing: `src/reveal.rs:42` (`clippy::needless_return`), `src/sidebar.rs:181` (`clippy::collapsible_if`) |
| `cargo build --release` | **PASS** | 0 warnings |

## 7. Gap Analysis vs. Aspiration Targets

| Indicator | Aspiration Target | Phase 0 Baseline | Status |
| --- | ---: | ---: | --- |
| RAM idle (`vault-100`) | < 50 MiB | **132.25 MiB** | Over target (macOS OpenGL/Glow + system fonts / `resvg` baseline; needs breakdown) |
| RAM habitual (`vault-100` multi-doc / `vault-1000` idle) | < 100 MiB | **139.31–146.56 MiB** | Over target |
| CPU idle | < 1% | **0.0%** | **Met** |
| Warm startup (`vault-100`) | < 500 ms | 826.4 ms incl. 45 settle frames + screenshot (pure first-frame unmeasured) | Needs direct instrumentation |
| Search in 1,000 notes | < 100 ms | **0.10–2.39 ms** | **Met** |
| UI stalls during Mermaid | None perceptible | Complex diagram ~198 ms (background thread, but unbounded spawn + no debounce + `clear()` cache eviction) | Needs hardening |
| Per-frame `all_tags()` in `vault-10000` | << 16.6 ms | **16.19 ms/frame** | **Critical bottleneck** |

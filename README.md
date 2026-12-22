# KartaMD

A fast, minimal desktop Markdown notes app written in Rust. Fork of [plaintextlab/scrap](https://github.com/plaintextlab/scrap) under the MIT license, enhanced for desktop workflows with tabs, preview tabs, a Zed-style `Ctrl+Tab` MRU switcher, offline Mermaid diagrams with Figma-style pan/zoom, syntax highlighting, find & replace, outline, tags browser, daily notes, customizable menus, and native macOS keep-in-Dock behavior.

Your notes are plain `.md` files in a folder, and sync is just git. Runs on Windows, macOS and Linux.

## Fork Attribution

KartaMD is based on [Scrap](https://github.com/plaintextlab/scrap) (`Copyright (c) 2026 Bita`) and retains the original [MIT License](LICENSE). The `android/` client and `core/` (`scrap-core`) are kept intact for future maintenance.

## Why KartaMD — Native Performance

Unlike Electron/WebView note apps (Obsidian, Logseq, Notion, etc.) that bundle a browser engine and Node.js runtime, KartaMD compiles to a single native binary with zero web runtime:

- **Single 15.7 MiB native binary** (Rust + `egui`/Glow) — zero Chromium, zero Node.js, zero WebView, zero telemetry.
- **0.0% idle CPU & 4 OS threads** — completely idle when you aren't typing.
- **Plain `.md` files with atomic persistence** — same-dir temp write + `sync_all` + atomic replace, external-edit conflict detection, and zero proprietary DB lock-in (opens existing Obsidian vaults as-is).
- **Native offline Mermaid** — fixed 2-worker pool, 250 ms edit debounce, byte-bounded LRU cache with `forget_image` eviction, and zero browser engine.
- **Hardened Git sync & updater** — vault repo-root boundary check, `.gitignore` + atomic temp-file guards, mandatory SHA-256 checksum, HTTPS-only URL, and filename sanitization on updates.

### Reproducible Benchmarks

Measured on macOS 26.5.2, Apple M2 (8-core), 16 GiB RAM, `rustc 1.100.1`, `--release`. Synthetic vaults (links, images, YAML front matter, Mermaid diagrams) generated deterministically with seed `42`:

| Metric | 100 notes | 1,000 notes | 10,000 notes | Gain vs Phase 0 |
| --- | ---: | ---: | ---: | ---: |
| Release binary size | 15.70 MiB | 15.70 MiB | 15.70 MiB | — |
| Idle GUI RAM (macOS Glow) | 131.8 MiB | 133.6 MiB | 158.7 MiB | −30.0 MiB on 10k |
| Idle CPU / OS threads | 0.0% (4 threads) | 0.0% (4 threads) | 0.0% (4 threads)* | — |
| Incremental vault rescan | 1.01 ms | 3.92 ms | 39.18 ms | **12.7×** faster on 10k |
| Tag listing (`all_tags()`) | 0.001 ms | 0.000 ms | 0.001 ms | **~16,000×** faster on 10k |
| Tag search (`#mermaid`) | 0.034 ms | 0.51 ms | 4.20 ms | **5.2×** faster on 10k |
| Full-text search (`zephyr_unique_42`) | 0.078 ms | 0.64 ms | 6.38 ms | << 100 ms |
| Backlinks lookup | 0.024 ms | 0.19 ms | 2.17 ms | — |
| Quality gate | 86 passing tests | `clippy -D warnings`: 0 warnings | — | +25 tests, clean Clippy |

<sub>*0.0% CPU at idle (`@8s`); occasional 1.5% housekeeping tick observed on the 10k vault sample (`@14s`). Note: the ~132–134 MiB idle RSS floor on macOS is dominated by AppKit + OpenGL/Glow driver buffers—`vault-100` (0.17 MiB of notes) and `vault-1000` (1.40 MiB of notes) differ by only 1.8 MiB.</sub>

Full methodology, phase-by-phase comparisons, and logs:
[`docs/performance/RESULTS.md`](docs/performance/RESULTS.md) · [`docs/performance/BASELINE.md`](docs/performance/BASELINE.md) · [`docs/performance/PROGRESS.md`](docs/performance/PROGRESS.md) · [`scripts/gen-bench-vault.py`](scripts/gen-bench-vault.py)

Reproduce the benchmark vaults locally:

```sh
python3 scripts/gen-bench-vault.py /tmp/kartamd-bench
```

## Features

- **Vault = any folder** of markdown files. Hidden folders (`.git`, `.obsidian`, …) are ignored, so an existing Obsidian vault opens as-is.
- **Horizontal tabs & preview tabs (configurable):**
  - Single-click opens a note in a temporary *italic* **preview tab** (reused until promoted); double-click, editing, or right-click → **Keep open** makes it permanent.
  - **Zed-style MRU switcher** (`Ctrl+Tab` / `Ctrl+Shift+Tab`) with live preview of open tab names and folders.
  - **`N ⌄` open tabs dropdown** with vertical scroll, per-tab close, *Close others*, and *Close all*.
  - Horizontal scrollbar (`VisibleWhenNeeded`), vertical wheel scrolling over the tab bar, `‹`/`›` overflow buttons, and reorder/reopen shortcuts.
- **Offline Mermaid diagrams:** Renders ```` ```mermaid ```` fenced blocks directly in Read and Split view using `mermaid-rs-renderer` + `resvg`, with Code/Diagram/Copy/Expand controls and a toggle in Settings.
- **Figma-style pan & zoom modal:** Click any Mermaid diagram or local image to inspect with drag-to-pan, mouse-wheel pan, pinch/Ctrl+scroll cursor-centered zoom, double-click Fit/100%, and keyboard navigation (`+`/`−`, `1` Fit, `0` 100%, arrows, `Esc`).
- **Syntax highlighting & code copy button** for fenced code blocks, themed with your active palette.
- **Wide content support:** Horizontal scrolling + striped tables, readable line length toggle (760 px column vs full width), and Word Wrap on/off.
- **Find & Replace in note** (`Cmd/Ctrl+F`, `Cmd/Ctrl+H`) plus a magnifying glass button in the note header.
- **Outline panel & Tags browser:** Headings outline tab alongside Backlinks/Links, and a sidebar Tags browser with grouped front-matter tags/properties dropdown.
- **Daily notes** (`Cmd/Ctrl+Shift+D`) and calendar button in the sidebar.
- **Customizable menus & tabbed Settings:** Choose exactly which items appear in note right-click, note header `⋯`, folder right-click, and vault header menus.
- **Folders, wiki links, attachments, checklists, pins, colors, trash, and git sync** — all inherited from Scrap.
- **Themes:** Gruvbox (default), Everforest, Nord, Catppuccin, Solarized and Tokyo Night, each in light and dark mode.
- **macOS keep-in-Dock:** Closing the window hides KartaMD in the Dock instead of quitting (`Cmd+Q` quits cleanly); configurable in Settings.
- **Copy path / relative path / wiki link**, open in default app, open in terminal, collapse/expand all folders.

## Shortcuts

`Ctrl` is `Cmd` on macOS (except `Ctrl+Tab` / `Ctrl+PageUp` / `Ctrl+PageDown` which use `Ctrl`).

| Keys | Action |
| --- | --- |
| `Ctrl+K` / `Ctrl+P` / `Ctrl+O` | Search notes (`Shift+Enter` creates a note) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Preview & switch open tabs (MRU) |
| `Ctrl+Shift+O` | Open tabs switcher |
| `Ctrl+Shift+[` / `]` | Previous / next tab |
| `Ctrl+Alt+Shift+←` / `→` | Move active tab left / right |
| `Ctrl+Shift+T` | Reopen last closed tab |
| `Ctrl+1–9` | Switch to tab 1–9 |
| `Ctrl+W` | Close active tab |
| `Ctrl+F` / `Ctrl+H` | Find / find and replace in note |
| `Ctrl+Shift+D` | Today's daily note |
| `Ctrl+N` / `Ctrl+Shift+N` | New note / new folder |
| `Ctrl+E` | Switch between Edit and Read |
| `Ctrl+B` / `Ctrl+I` | Bold / italic |
| `Ctrl+\` | Show or hide the sidebar |
| `Ctrl+S` | Save now (autosave is always on) |
| `Ctrl+Shift+S` | Git sync |
| `Ctrl+Alt+←` / `→` | Back / forward |
| `Ctrl+click` | Follow link in the editor |
| `Ctrl +` / `Ctrl -` | Zoom |
| `Esc` | Close modal, Trash, or Settings |

Run `kartamd <folder>` to open a specific folder. `KARTAMD_CONFIG_DIR` keeps settings in another folder (falls back to `SCRAP_CONFIG_DIR`).

## Git Sync

The desktop app shells out to your installed `git`, so it uses your existing SSH keys, credential manager and config.

- **New vault:** open a folder, then go to Settings → Sync & Updates → *Set up git* → *Add remote…*
- **Second machine:** on the welcome screen choose *Clone from git*.
- **Conflicts:** if the same note was edited on two machines, both versions are kept (`Note (conflict).md`).

## Building

Requires a [Rust toolchain](https://rustup.rs) and `git` on the PATH.

```sh
cargo build --release
```

The binary is at `target/release/kartamd` (`kartamd.exe` on Windows).

### macOS user-space install (no root needed)

```sh
./scripts/install-macos.sh
```

This builds with `KARTAMD_VERSION` unset (auto-updater disabled for local builds), assembles `KartaMD.app`, clears extended attributes, ad-hoc signs it, and installs to `~/apps/KartaMD.app` (or a custom directory passed as the first argument / `KARTAMD_INSTALL_DIR`).

### Linux dependencies

```sh
sudo apt install libxkbcommon-dev libgl1-mesa-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev
```

### Tests

```sh
cargo test --workspace
```

### Downloads (Releases)

Releases will be published at [github.com/nayosx/kartamd/releases](https://github.com/nayosx/kartamd/releases):

| System | Download |
| --- | --- |
| Windows (x64) | `kartamd-v…-windows-x64-setup.exe` or `kartamd-v…-windows-x64.exe` |
| macOS (Universal) | `kartamd-v…-macos-universal.dmg` |
| Linux (x86_64) | `.AppImage`, `.deb`, `.rpm` or `.flatpak` |

### Project layout

| Path | What |
| --- | --- |
| `core/` | `scrap-core`: vault, links, rename, move, trash, search, attachments (shared with Android) |
| `src/` | Desktop app (egui), Mermaid renderer, syntax highlighter, tabs, and git sync |
| `assets/fonts/` | Inter and JetBrains Mono (SIL Open Font License), embedded in the desktop app |
| `scripts/` | Local install helper (`install-macos.sh`) and reproducible benchmark vault generator (`gen-bench-vault.py`) |
| `docs/performance/` | Baseline, phase-by-phase optimization log, and reproducible benchmark results |
| `android/rust/` | JNI bridge exposing `scrap-core` to Kotlin (kept for future maintenance) |
| `android/app/` | Android app (Kotlin, Jetpack Compose, Material 3) |

### Building the Android app

Needs the Android SDK + NDK, JDK 17, Gradle 8.11+ and [cargo-ndk](https://github.com/bbqsrc/cargo-ndk):

```sh
rustup target add aarch64-linux-android
cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release -p scrap-android
cd android && gradle assembleRelease
```

#!/usr/bin/env python3
"""Generate reproducible benchmark Markdown vaults for KartaMD (100, 1,000, 10,000 notes).

Usage:
    python3 scripts/gen-bench-vault.py [output-dir]
Default output-dir: /tmp/kartamd-bench

Uses only the Python standard library and a fixed PRNG seed (42) for reproducibility.
"""

import os
import random
import struct
import sys
import zlib

FOLDERS = [
    "projects/backend",
    "projects/desktop",
    "projects/mobile",
    "areas/engineering",
    "areas/operations",
    "resources/rust",
    "resources/databases",
    "resources/architecture",
    "daily/2026",
    "archive/notes",
]

TAGS = [
    "rust", "desktop", "egui", "mermaid", "architecture", "performance",
    "database", "sync", "git", "design", "notes", "testing", "gestión", "área",
]

COLORS = ["red", "orange", "yellow", "green", "aqua", "blue", "purple", "gray"]

WORDS = [
    "latency", "throughput", "memory", "buffer", "cache", "index", "vault",
    "markdown", "diagram", "render", "texture", "layout", "thread", "queue",
    "atomic", "fsync", "backup", "conflict", "branch", "commit", "snapshot",
    "unicode", "parser", "syntax", "scroll", "viewport", "cursor", "search",
    "backlink", "outline", "folder", "attachment", "checksum", "release",
    "architecture", "workflow", "pipeline", "metrics", "baseline", "stability",
    "consistency", "resilience", "allocation", "borrowing", "ownership", "window",
]

MERMAID_FLOW = """```mermaid
flowchart TD
    A[Start] --> B{Cached?}
    B -->|Yes| C[Return SVG]
    B -->|No| D[Enqueue job]
    D --> E[Render SVG]
    E --> F[Store LRU]
    F --> C
```"""

MERMAID_SEQ = """```mermaid
sequenceDiagram
    participant UI as Editor UI
    participant Pool as Render Pool
    participant Cache as LRU Cache
    UI->>Cache: Lookup key
    Cache-->>UI: Miss
    UI->>Pool: Submit diagram
    Pool-->>Cache: Store SVG bytes
    Pool-->>UI: Request repaint
```"""


def complex_mermaid(idx: int) -> str:
    lines = ["```mermaid", "flowchart LR"]
    for i in range(1, 25):
        lines.append(f"    N{i}[Step {i}_{idx % 7}] --> N{i + 1}[Step {i + 1}]")
    lines.append("    N5 --> N12")
    lines.append("    N10 --> N20")
    lines.append("    N15 --> N25")
    lines.append("```")
    return "\n".join(lines)


def make_png(width: int, height: int, r: int, g: int, b: int) -> bytes:
    """Minimal valid RGB PNG built with Python stdlib."""
    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    raw = bytearray()
    for y in range(height):
        raw.append(0)
        for x in range(width):
            raw.append((r + x) & 0xFF)
            raw.append((g + y) & 0xFF)
            raw.append(b)
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")


def make_paragraph(rng: random.Random, min_w: int = 24, max_w: int = 44) -> str:
    n = rng.randint(min_w, max_w)
    sent = [rng.choice(WORDS) for _ in range(n)]
    sent[0] = sent[0].capitalize()
    return " ".join(sent) + "."


def build_vault(out_root: str, count: int, seed: int = 42) -> tuple[int, int]:
    rng = random.Random(seed + count)
    vault_dir = os.path.join(out_root, f"vault-{count}")
    os.makedirs(vault_dir, exist_ok=True)
    attach_dir = os.path.join(vault_dir, ".attachments")
    os.makedirs(attach_dir, exist_ok=True)

    # Generate 2 small deterministic sample PNG attachments.
    img_names = ["sample-chart.png", "sample-diagram.png"]
    with open(os.path.join(attach_dir, img_names[0]), "wb") as f:
        f.write(make_png(256, 160, 40, 120, 180))
    with open(os.path.join(attach_dir, img_names[1]), "wb") as f:
        f.write(make_png(256, 160, 180, 120, 40))

    names = [f"Note-{i:05d}" for i in range(count)]
    total_bytes = 0

    for i in range(count):
        folder = FOLDERS[i % len(FOLDERS)]
        abs_folder = os.path.join(vault_dir, folder)
        os.makedirs(abs_folder, exist_ok=True)

        tags = rng.sample(TAGS, k=rng.randint(1, 4))
        has_mermaid = (i % 7 == 0)
        if has_mermaid and "mermaid" not in tags:
            tags.append("mermaid")
        fm = ["---", f"tags: [{', '.join(tags)}]", f"area: {folder.split('/')[0]}"]
        if i % 50 == 0:
            fm.append("pinned: true")
        if i % 20 == 0:
            fm.append(f"color: {COLORS[i % len(COLORS)]}")
        fm.append("---")

        # Deterministic wikilink graph including a hub note (Note-00000) for backlink tests.
        targets = []
        if i != 0 and i % 4 == 0:
            targets.append(names[0])
        for _ in range(rng.randint(1, 4)):
            targets.append(names[rng.randint(0, count - 1)])
        link_line = "Related: " + " · ".join(f"[[{t}]]" for t in targets)

        parts = [
            "\n".join(fm),
            f"# {names[i]} — {folder.split('/')[-1].title()} Overview",
            make_paragraph(rng),
            link_line,
            "## Details",
            make_paragraph(rng, 28, 52),
            "- [x] Initial draft verified",
            "- [ ] Review metrics and memory usage",
            "- [ ] Validate cross-platform behavior",
            "```rust",
            f"pub fn note_metric_{i % 100}(n: usize) -> usize {{",
            "    n.saturating_mul(2).saturating_add(1)",
            "}",
            "```",
            "| Metric | Target | Status |",
            "| --- | --- | --- |",
            "| Idle RAM | < 50 MB | Pending |",
            "| Idle CPU | < 1% | Pending |",
            f"| Search | < 100 ms | Note {i} |",
        ]

        # Rare unique keyword for negative/needle search benchmark.
        if i == count // 2:
            parts.append("Unique marker: zephyr_unique_42")

        # Include local image in ~10% of notes (with relative path from folder depth 2).
        if i % 10 == 0:
            img = img_names[(i // 10) % len(img_names)]
            parts.append(f"![Attachment](../../.attachments/{img})")

        # Include Mermaid diagram in ~15% of notes.
        if has_mermaid:
            parts.append("### Diagram")
            kind = (i // 7) % 3
            if kind == 0:
                parts.append(MERMAID_FLOW)
            elif kind == 1:
                parts.append(MERMAID_SEQ)
            else:
                parts.append(complex_mermaid(i))

        # Make ~1% of documents larger (~25-35 KB) to test large-doc paths.
        if i % 100 == 0 or (count <= 100 and i == 1):
            parts.append("## Extended Notes")
            for s in range(45):
                parts.append(f"### Section {s + 1}")
                parts.append(make_paragraph(rng, 55, 85))

        content = "\n\n".join(parts) + "\n"
        encoded = content.encode("utf-8")
        with open(os.path.join(abs_folder, f"{names[i]}.md"), "wb") as f:
            f.write(encoded)
        total_bytes += len(encoded)

    return count, total_bytes


def main() -> None:
    out_root = sys.argv[1] if len(sys.argv) > 1 else "/tmp/kartamd-bench"
    os.makedirs(out_root, exist_ok=True)
    for size in (100, 1000, 10000):
        n, total = build_vault(out_root, size)
        print(f"vault-{n}: {n} notes, {total:,} bytes ({total / (1024 * 1024):.2f} MiB)")


if __name__ == "__main__":
    main()

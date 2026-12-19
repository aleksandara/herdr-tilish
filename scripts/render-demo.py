#!/usr/bin/env python3
"""Render assets/demo.gif showcasing herdr-tilish live layout switching."""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

WIDTH, HEIGHT = 1280, 740
FPS = 12
TOP_BAR_H = 38
BOTTOM_BAR_H = 36
PAD = 12
GAP = 8
RADIUS = 10

# Catppuccin Mocha palette (matches herdr-omni-launcher demo)
CRUST = "#11111b"
MANTLE = "#181825"
BASE = "#1e1e2e"
SURFACE0 = "#313244"
SURFACE1 = "#45475a"
OVERLAY0 = "#6c7086"
SUBTEXT = "#a6adc8"
TEXT = "#cdd6f4"
BLUE = "#89b4fa"
LAVENDER = "#b4befe"
MAUVE = "#cba6f7"
GREEN = "#a6e3a1"
YELLOW = "#f9e2af"
PEACH = "#fab387"
RED = "#f38ba8"
TEAL = "#94e2d5"
SKY = "#89dceb"


def load_font(size: int) -> ImageFont.FreeTypeFont:
    candidates = [
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/SFNSMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ]
    for path in candidates:
        if os.path.exists(path):
            return ImageFont.truetype(path, size)
    return ImageFont.load_default()


FONT_SM = load_font(12)
FONT_MD = load_font(14)
FONT_BOLD = load_font(14)
FONT_TITLE = load_font(13)

PANE_CONTENT = {
    "p1": {
        "title": "p1  nvim src/auth.rs",
        "accent": MAUVE,
        "lines": [
            [("//! JWT verification for acme-api", OVERLAY0)],
            [("", TEXT)],
            [("pub enum ", MAUVE), ("AuthError", YELLOW), (" {", TEXT)],
            [("    MissingHeader,", TEXT)],
            [("    InvalidSignature,", TEXT)],
            [("    Expired,", TEXT)],
            [("}", TEXT)],
            [("", TEXT)],
            [("pub fn ", MAUVE), ("verify_token", BLUE), ("(", TEXT)],
            [("    token: ", TEXT), ("&str", TEAL), (",", TEXT)],
            [("    secret: ", TEXT), ("&str", TEAL), (",", TEXT)],
            [("    now: ", TEXT), ("u64", TEAL), (", exp: ", TEXT), ("u64", TEAL), (",", TEXT)],
            [(") -> ", TEXT), ("Result", YELLOW), ("<", TEXT), ("Claims", YELLOW), (", ", TEXT), ("AuthError", YELLOW), ("> {", TEXT)],
            [("    if ", MAUVE), ("token.is_empty() || secret.is_empty() {", TEXT)],
            [("        return ", MAUVE), ("Err", YELLOW), ("(AuthError::InvalidSignature);", TEXT)],
            [("    }", TEXT)],
            [("    if ", MAUVE), ("exp <= now {", TEXT)],
            [("        return ", MAUVE), ("Err", YELLOW), ("(AuthError::Expired);", TEXT)],
            [("    }", TEXT)],
            [("    decode_verified(token, secret)", BLUE)],
            [("}", TEXT)],
        ],
    },
    "p2": {
        "title": "p2  agent — code-review",
        "accent": TEAL,
        "lines": [
            [("❯ ", BLUE), ("review uncommitted changes in src/", TEXT)],
            [("", TEXT)],
            [("● ", GREEN), ("Read ", BLUE), ("src/auth.rs, src/router.rs", SUBTEXT)],
            [("● ", GREEN), ("Ran ", BLUE), ("cargo test --all-targets", SUBTEXT)],
            [("", TEXT)],
            [("  Findings:", TEXT)],
            [("  ✓ ", GREEN), ("Expiry check handles clock skew", TEXT)],
            [("  ✓ ", GREEN), ("No unsafe blocks in crate", TEXT)],
            [("  ✓ ", GREEN), ("All 24 tests passing (0.18s)", TEXT)],
            [("", TEXT)],
            [("  Ready to open PR.", PEACH)],
            [("", TEXT)],
            [("❯ ", BLUE), ("_", OVERLAY0)],
        ],
    },
    "p3": {
        "title": "p3  cargo watch -x test",
        "accent": GREEN,
        "lines": [
            [("❯ ", BLUE), ("cargo test --locked", TEXT)],
            [("   Compiling acme-api v0.4.2", OVERLAY0)],
            [("    Finished `test` profile [0.82s]", OVERLAY0)],
            [("     Running unittests src/lib.rs", SUBTEXT)],
            [("", TEXT)],
            [("test auth::rejects_expired ... ", TEXT), ("ok", GREEN)],
            [("test auth::rejects_empty   ... ", TEXT), ("ok", GREEN)],
            [("test auth::accepts_valid   ... ", TEXT), ("ok", GREEN)],
            [("test router::healthz_200   ... ", TEXT), ("ok", GREEN)],
            [("", TEXT)],
            [("test result: ", TEXT), ("ok", GREEN), (". 24 passed; 0 failed", TEXT)],
        ],
    },
    "p4": {
        "title": "p4  server — cargo run",
        "accent": YELLOW,
        "lines": [
            [("❯ ", BLUE), ("cargo run --release", TEXT)],
            [("  acme-api listening on http://127.0.0.1:8080", SKY)],
            [("", TEXT)],
            [("INFO  ", GREEN), ("GET /healthz          ", TEXT), ("200  0.4ms", GREEN)],
            [("INFO  ", GREEN), ("POST /v1/auth/verify  ", TEXT), ("200  1.2ms", GREEN)],
            [("WARN  ", YELLOW), ("POST /v1/auth/verify  ", TEXT), ("401  0.3ms", PEACH)],
            [("INFO  ", GREEN), ("GET /v1/users/me      ", TEXT), ("200  0.9ms", GREEN)],
            [("INFO  ", GREEN), ("GET /metrics          ", TEXT), ("200  0.2ms", GREEN)],
        ],
    },
}


def compute_rects(layout: str, panes: list[str], area: tuple[int, int, int, int]) -> dict[str, tuple[int, int, int, int]]:
    x, y, w, h = area
    n = len(panes)
    if n == 1:
        return {panes[0]: (x, y, w, h)}

    def stack_v(ids: list[str], bx: int, by: int, bw: int, bh: int) -> dict[str, tuple[int, int, int, int]]:
        out = {}
        k = len(ids)
        each_h = (bh - GAP * (k - 1)) // k
        cy = by
        for i, pid in enumerate(ids):
            ch = bh - (cy - by) if i == k - 1 else each_h
            out[pid] = (bx, cy, bw, ch)
            cy += ch + GAP
        return out

    def stack_h(ids: list[str], bx: int, by: int, bw: int, bh: int) -> dict[str, tuple[int, int, int, int]]:
        out = {}
        k = len(ids)
        each_w = (bw - GAP * (k - 1)) // k
        cx = bx
        for i, pid in enumerate(ids):
            cw = bw - (cx - bx) if i == k - 1 else each_w
            out[pid] = (cx, by, cw, bh)
            cx += cw + GAP
        return out

    if layout == "main-vertical":
        left_w = (w - GAP) // 2
        right_x = x + left_w + GAP
        right_w = w - left_w - GAP
        out = {panes[0]: (x, y, left_w, h)}
        out.update(stack_v(panes[1:], right_x, y, right_w, h))
        return out

    if layout == "main-horizontal":
        top_h = (h - GAP) // 2
        bot_y = y + top_h + GAP
        bot_h = h - top_h - GAP
        out = {panes[0]: (x, y, w, top_h)}
        out.update(stack_h(panes[1:], x, bot_y, w, bot_h))
        return out

    if layout == "even-horizontal":
        return stack_h(panes, x, y, w, h)

    if layout == "even-vertical":
        return stack_v(panes, x, y, w, h)

    if layout == "tiled":
        cols = 2
        col_w = (w - GAP) // cols
        half = (n + 1) // 2
        out = stack_v(panes[:half], x, y, col_w, h)
        out.update(stack_v(panes[half:], x + col_w + GAP, y, w - col_w - GAP, h))
        return out

    return {panes[0]: (x, y, w, h)}


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def ease_out_cubic(t: float) -> float:
    return 1.0 - (1.0 - t) ** 3


def draw_pane(
    draw: ImageDraw.ImageDraw,
    pid: str,
    rect: tuple[float, float, float, float],
    focused: bool,
) -> None:
    x, y, w, h = rect
    x1, y1, x2, y2 = int(round(x)), int(round(y)), int(round(x + w)), int(round(y + h))
    if x2 - x1 < 40 or y2 - y1 < 30:
        return

    border_col = BLUE if focused else SURFACE1
    border_w = 2 if focused else 1
    draw.rounded_rectangle([x1, y1, x2, y2], radius=RADIUS, fill=BASE, outline=border_col, width=border_w)

    # Header strip
    header_h = 26
    draw.rounded_rectangle([x1 + border_w, y1 + border_w, x2 - border_w, y1 + header_h], radius=RADIUS - 2, fill=SURFACE0 if focused else MANTLE)
    draw.rectangle([x1 + border_w, y1 + header_h - 8, x2 - border_w, y1 + header_h], fill=SURFACE0 if focused else MANTLE)

    info = PANE_CONTENT[pid]
    dot_col = BLUE if focused else info["accent"]
    draw.ellipse([x1 + 10, y1 + 9, x1 + 18, y1 + 17], fill=dot_col)
    draw.text((x1 + 25, y1 + 6), info["title"], font=FONT_SM, fill=TEXT if focused else SUBTEXT)

    # Content lines clipped cleanly to pane interior
    cx = x1 + 14
    cy = y1 + header_h + 10
    line_h = 20
    max_y = y2 - 14
    max_x = x2 - 14
    for segments in info["lines"]:
        if cy + line_h > max_y:
            break
        sx = cx
        for seg_text, seg_color in segments:
            if not seg_text:
                continue
            bbox = draw.textbbox((0, 0), seg_text, font=FONT_MD)
            tw = bbox[2] - bbox[0]
            if sx + tw > max_x:
                # Truncate gracefully
                avail_chars = max(0, int((max_x - sx) / 8.5))
                if avail_chars > 1:
                    draw.text((sx, cy), seg_text[: avail_chars - 1] + "…", font=FONT_MD, fill=seg_color)
                break
            draw.text((sx, cy), seg_text, font=FONT_MD, fill=seg_color)
            sx += tw
        cy += line_h


def render_frame(
    rects: dict[str, tuple[float, float, float, float]],
    focused: str,
    layout_name: str,
    toast_key: str,
    toast_desc: str,
    pane_count: int,
    toast_alpha: float = 1.0,
) -> Image.Image:
    img = Image.new("RGB", (WIDTH, HEIGHT), CRUST)
    draw = ImageDraw.Draw(img)

    # Top bar
    draw.rectangle([0, 0, WIDTH, TOP_BAR_H], fill=MANTLE)
    draw.line([(0, TOP_BAR_H), (WIDTH, TOP_BAR_H)], fill=SURFACE0, width=1)
    # Traffic light dots
    for i, col in enumerate([RED, YELLOW, GREEN]):
        dx = 16 + i * 20
        draw.ellipse([dx, 13, dx + 12, 25], fill=col)
    title = "herdr  ·  acme-api  ·  tab 1: dev"
    bbox = draw.textbbox((0, 0), title, font=FONT_TITLE)
    draw.text(((WIDTH - (bbox[2] - bbox[0])) // 2, 11), title, font=FONT_TITLE, fill=SUBTEXT)
    badge = "herdr-tilish"
    bb = draw.textbbox((0, 0), badge, font=FONT_SM)
    bw = bb[2] - bb[0]
    draw.rounded_rectangle([WIDTH - bw - 30, 8, WIDTH - 14, 30], radius=6, fill=SURFACE0)
    draw.text((WIDTH - bw - 22, 12), badge, font=FONT_SM, fill=BLUE)

    # Panes
    for pid, r in rects.items():
        draw_pane(draw, pid, r, pid == focused)

    # Bottom status bar
    by = HEIGHT - BOTTOM_BAR_H
    draw.rectangle([0, by, WIDTH, HEIGHT], fill=MANTLE)
    draw.line([(0, by), (WIDTH, by)], fill=SURFACE0, width=1)

    layout_pill = f"  layout: {layout_name}  "
    lb = draw.textbbox((0, 0), layout_pill, font=FONT_SM)
    lw = lb[2] - lb[0]
    draw.rounded_rectangle([14, by + 6, 14 + lw, by + 30], radius=6, fill=BLUE)
    draw.text((14, by + 11), layout_pill, font=FONT_SM, fill=CRUST)

    panes_txt = f"panes: {pane_count}   auto-tile: on"
    draw.text((14 + lw + 16, by + 11), panes_txt, font=FONT_SM, fill=SUBTEXT)

    if toast_key and toast_alpha > 0.1:
        key_txt = f" {toast_key} "
        kb = draw.textbbox((0, 0), key_txt, font=FONT_SM)
        kw = kb[2] - kb[0]
        desc_txt = f"  →  {toast_desc}"
        db = draw.textbbox((0, 0), desc_txt, font=FONT_SM)
        dw = db[2] - db[0]
        total_w = kw + dw + 24
        tx = WIDTH - total_w - 14
        draw.rounded_rectangle([tx, by + 6, tx + kw + 8, by + 30], radius=5, fill=MAUVE)
        draw.text((tx + 4, by + 11), key_txt, font=FONT_SM, fill=CRUST)
        draw.text((tx + kw + 10, by + 11), desc_txt, font=FONT_SM, fill=TEXT)

    return img


def main() -> None:
    out_path = Path("assets/demo.gif")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    area = (PAD, TOP_BAR_H + PAD, WIDTH - PAD * 2, HEIGHT - TOP_BAR_H - BOTTOM_BAR_H - PAD * 2)

    # Sequence of states: (layout, pane_order, focused, toast_key, toast_desc, hold_frames, trans_frames)
    steps = [
        ("main-vertical", ["p1"], "p1", "", "auto-tiling enabled", 14, 0),
        ("main-vertical", ["p1", "p2"], "p2", "alt+enter", "herdr-tilish.new-pane", 14, 5),
        ("main-vertical", ["p1", "p2", "p3"], "p3", "alt+enter", "herdr-tilish.new-pane", 14, 5),
        ("main-vertical", ["p1", "p2", "p3", "p4"], "p4", "alt+enter", "herdr-tilish.new-pane", 18, 5),
        ("main-horizontal", ["p1", "p2", "p3", "p4"], "p1", "alt+s", "herdr-tilish.main-horizontal", 22, 7),
        ("tiled", ["p1", "p2", "p3", "p4"], "p1", "alt+t", "herdr-tilish.tiled", 22, 7),
        ("even-horizontal", ["p1", "p2", "p3", "p4"], "p2", "alt+shift+v", "herdr-tilish.even-horizontal", 22, 7),
        ("even-vertical", ["p1", "p2", "p3", "p4"], "p2", "alt+shift+s", "herdr-tilish.even-vertical", 22, 7),
        ("main-vertical", ["p1", "p2", "p3", "p4"], "p1", "alt+v", "herdr-tilish.main-vertical", 18, 7),
        ("main-vertical", ["p2", "p1", "p3", "p4"], "p2", "swap-next", "herdr-tilish.swap-next (preserves panes)", 24, 7),
    ]

    with tempfile.TemporaryDirectory() as tmp:
        frame_idx = 0
        prev_rects: dict[str, tuple[int, int, int, int]] | None = None

        for layout, panes, focused, tkey, tdesc, hold, trans in steps:
            target_rects = compute_rects(layout, panes, area)

            if prev_rects is not None and trans > 0:
                for i in range(1, trans + 1):
                    t = ease_out_cubic(i / trans)
                    interp: dict[str, tuple[float, float, float, float]] = {}
                    for pid in panes:
                        tr = target_rects[pid]
                        if pid in prev_rects:
                            pr = prev_rects[pid]
                            interp[pid] = tuple(lerp(pr[j], tr[j], t) for j in range(4))  # type: ignore[assignment]
                        else:
                            # Fade/slide new pane in from bottom-right slightly
                            start = (tr[0] + 18, tr[1] + 18, max(20, tr[2] - 36), max(20, tr[3] - 36))
                            interp[pid] = tuple(lerp(start[j], tr[j], t) for j in range(4))  # type: ignore[assignment]
                    img = render_frame(interp, focused, layout, tkey, tdesc, len(panes))
                    img.save(f"{tmp}/frame_{frame_idx:04d}.png")
                    frame_idx += 1

            for _ in range(hold):
                img = render_frame(
                    {k: tuple(float(v) for v in val) for k, val in target_rects.items()},  # type: ignore[misc]
                    focused,
                    layout,
                    tkey,
                    tdesc,
                    len(panes),
                )
                img.save(f"{tmp}/frame_{frame_idx:04d}.png")
                frame_idx += 1

            prev_rects = target_rects

        print(f"Rendered {frame_idx} frames; encoding {out_path} with ffmpeg...")
        palette = f"{tmp}/palette.png"
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-framerate",
                str(FPS),
                "-i",
                f"{tmp}/frame_%04d.png",
                "-vf",
                "palettegen=max_colors=128:stats_mode=diff",
                palette,
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-framerate",
                str(FPS),
                "-i",
                f"{tmp}/frame_%04d.png",
                "-i",
                palette,
                "-lavfi",
                "paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle",
                "-loop",
                "0",
                str(out_path),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    size_kb = out_path.stat().st_size / 1024
    print(f"Wrote {out_path} ({size_kb:.1f} KiB)")


if __name__ == "__main__":
    main()

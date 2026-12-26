#!/usr/bin/env python3
"""Generate PNG and multi-resolution ICO icons for Project NEXUS.

Renders the official Project NEXUS geometric app icon into:
  - 32x32.png
  - 128x128.png
  - 128x128@2x.png (256x256, Tauri 2 HiDPI convention)
  - 256x256.png
  - 512x512.png
  - icon.png (512x512)
  - icon.ico (multi-resolution: 16, 24, 32, 48, 64, 128, 256)

Renderer selection (`--renderer auto`):
  1. `rsvg`   — rasterizes `assets/branding/nexus-icon.svg` using `rsvg-convert`
                for exact vector fidelity.
  2. `pillow` — pure-Python Pillow 4x supersampled procedural renderer of the
                exact same NEXUS geometric icon specification (zero external
                CLI dependencies).

Usage:
  python3 scripts/generate_icons.py
  python3 scripts/generate_icons.py --out src-tauri/icons
  python3 scripts/generate_icons.py --renderer pillow --out assets/branding/icons
"""

from __future__ import annotations

import argparse
import io
import math
import shutil
import struct
import subprocess
import sys
from pathlib import Path
from typing import Dict, Iterable, List, Tuple

try:
    from PIL import Image, ImageChops, ImageDraw, ImageFilter

    HAS_PILLOW = True
except ImportError:
    HAS_PILLOW = False


PNG_TARGETS: List[Tuple[str, int]] = [
    ("32x32.png", 32),
    ("128x128.png", 128),
    ("128x128@2x.png", 256),
    ("256x256.png", 256),
    ("512x512.png", 512),
    ("icon.png", 512),
]

ICO_SIZES: List[int] = [16, 24, 32, 48, 64, 128, 256]

PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
ICO_MAGIC = b"\x00\x00\x01\x00"


def repo_root() -> Path:
    return Path(__file__).resolve().parent.parent


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def lerp_rgb(
    c0: Tuple[int, int, int], c1: Tuple[int, int, int], t: float
) -> Tuple[int, int, int]:
    t = max(0.0, min(1.0, t))
    return (
        int(round(lerp(c0[0], c1[0], t))),
        int(round(lerp(c0[1], c1[1], t))),
        int(round(lerp(c0[2], c1[2], t))),
    )


def sample_stops(
    stops: List[Tuple[float, Tuple[int, int, int]]], t: float
) -> Tuple[int, int, int]:
    t = max(0.0, min(1.0, t))
    for i in range(len(stops) - 1):
        t0, c0 = stops[i]
        t1, c1 = stops[i + 1]
        if t <= t1:
            local = 0.0 if t1 == t0 else (t - t0) / (t1 - t0)
            return lerp_rgb(c0, c1, local)
    return stops[-1][1]


def draw_capsule(
    draw: "ImageDraw.ImageDraw",
    p0: Tuple[float, float],
    p1: Tuple[float, float],
    width: float,
    fill: Tuple[int, int, int, int],
) -> None:
    """Draw a precision rounded-cap line segment (capsule)."""
    r = width / 2.0
    x0, y0 = p0
    x1, y1 = p1
    dx, dy = x1 - x0, y1 - y0
    length = math.hypot(dx, dy)
    if length > 1e-6:
        nx, ny = -dy / length * r, dx / length * r
        poly = [
            (x0 + nx, y0 + ny),
            (x1 + nx, y1 + ny),
            (x1 - nx, y1 - ny),
            (x0 - nx, y0 - ny),
        ]
        draw.polygon(poly, fill=fill)
    draw.ellipse((x0 - r, y0 - r, x0 + r, y0 + r), fill=fill)
    draw.ellipse((x1 - r, y1 - r, x1 + r, y1 + r), fill=fill)


def make_vertical_gradient(
    size: int,
    y_start: float,
    y_end: float,
    stops: List[Tuple[float, Tuple[int, int, int]]],
) -> "Image.Image":
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    px = img.load()
    span = max(1.0, y_end - y_start)
    for y in range(size):
        t = (y - y_start) / span
        r, g, b = sample_stops(stops, t)
        for x in range(size):
            px[x, y] = (r, g, b, 255)
    return img


def make_diagonal_gradient(
    size: int,
    p0: Tuple[float, float],
    p1: Tuple[float, float],
    stops: List[Tuple[float, Tuple[int, int, int]]],
) -> "Image.Image":
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    px = img.load()
    dx = p1[0] - p0[0]
    dy = p1[1] - p0[1]
    denom = max(1.0, dx * dx + dy * dy)
    for y in range(size):
        vy = y - p0[1]
        for x in range(size):
            vx = x - p0[0]
            t = (vx * dx + vy * dy) / denom
            r, g, b = sample_stops(stops, t)
            px[x, y] = (r, g, b, 255)
    return img


def render_master_pillow(master_size: int = 1024) -> "Image.Image":
    """Render the NEXUS geometric app icon procedurally via Pillow."""
    if not HAS_PILLOW:
        raise RuntimeError("Pillow (PIL) is required for procedural rendering.")

    s = master_size / 512.0
    canvas = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))

    # 1. Rounded-square obsidian-slate tile mask
    tile_box = (round(24 * s), round(24 * s), round(488 * s), round(488 * s))
    tile_radius = round(108 * s)
    tile_mask = Image.new("L", (master_size, master_size), 0)
    ImageDraw.Draw(tile_mask).rounded_rectangle(tile_box, radius=tile_radius, fill=255)

    # Tile background vertical gradient
    tile_bg = make_vertical_gradient(
        master_size,
        24 * s,
        488 * s,
        [
            (0.0, (0x19, 0x1E, 0x28)),
            (0.55, (0x11, 0x15, 0x1C)),
            (1.0, (0x0B, 0x0E, 0x14)),
        ],
    )

    # Subtle top-center studio ambient light
    sheen = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    spx = sheen.load()
    cx, cy, rad = 256 * s, 40 * s, 320 * s
    for y in range(master_size):
        dy = y - cy
        for x in range(master_size):
            d = math.hypot(x - cx, dy) / rad
            if d < 1.0:
                if d < 0.6:
                    t = d / 0.6
                    r, g, b = lerp_rgb((0x94, 0xA3, 0xB8), (0x3B, 0x82, 0xF6), t)
                    a = int(round(lerp(0.14, 0.04, t) * 255))
                else:
                    t = (d - 0.6) / 0.4
                    r, g, b = lerp_rgb((0x3B, 0x82, 0xF6), (0x0B, 0x0E, 0x14), t)
                    a = int(round(lerp(0.04, 0.0, t) * 255))
                spx[x, y] = (r, g, b, a)
    tile_bg = Image.alpha_composite(tile_bg, sheen)

    # Subtle inner hairline bevel
    bevel = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    ImageDraw.Draw(bevel).rounded_rectangle(
        (round(26 * s), round(26 * s), round(486 * s), round(486 * s)),
        radius=round(106 * s),
        outline=(255, 255, 255, 16),
        width=max(1, round(2 * s)),
    )
    tile_bg = Image.alpha_composite(tile_bg, bevel)
    canvas.paste(tile_bg, (0, 0), tile_mask)

    # Outer tile hairline border
    border_mask = Image.new("L", (master_size, master_size), 0)
    ImageDraw.Draw(border_mask).rounded_rectangle(
        tile_box,
        radius=tile_radius,
        outline=255,
        width=max(2, round(2.5 * s)),
    )
    border_grad = make_vertical_gradient(
        master_size,
        24 * s,
        488 * s,
        [
            (0.0, (0x3B, 0x45, 0x59)),
            (0.5, (0x23, 0x2A, 0x38)),
            (1.0, (0x17, 0x1C, 0x26)),
        ],
    )
    border_layer = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    border_layer.paste(border_grad, (0, 0), border_mask)
    canvas = Image.alpha_composite(canvas, border_layer)

    # 2. Subtle architectural cross-axis bus
    cross = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    draw_capsule(
        ImageDraw.Draw(cross),
        (156 * s, 356 * s),
        (356 * s, 156 * s),
        18 * s,
        (0x25, 0x30, 0x42, 255),
    )
    canvas = Image.alpha_composite(canvas, cross)

    # 3. Left & Right titanium pillars
    pillar_mask = Image.new("L", (master_size, master_size), 0)
    pm_draw = ImageDraw.Draw(pillar_mask)
    draw_capsule(pm_draw, (156 * s, 356 * s), (156 * s, 156 * s), 54 * s, 255)
    draw_capsule(pm_draw, (356 * s, 356 * s), (356 * s, 156 * s), 54 * s, 255)
    pillar_grad = make_vertical_gradient(
        master_size,
        128 * s,
        384 * s,
        [
            (0.0, (0xF8, 0xFA, 0xFC)),
            (0.65, (0xE2, 0xE8, 0xF0)),
            (1.0, (0xCB, 0xD5, 0xE1)),
        ],
    )
    pillar_layer = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    pillar_layer.paste(pillar_grad, (0, 0), pillar_mask)
    canvas = Image.alpha_composite(canvas, pillar_layer)

    # Open pillar terminal dimples
    dimples = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    d_draw = ImageDraw.Draw(dimples)
    for px_c, py_c in [(156 * s, 356 * s), (356 * s, 156 * s)]:
        r = 8 * s
        d_draw.ellipse((px_c - r, py_c - r, px_c + r, py_c + r), fill=(0x1E, 0x29, 0x3B, 140))
    canvas = Image.alpha_composite(canvas, dimples)

    # 4. Soft recessed separation shadow under diagonal bridge
    shadow = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    draw_capsule(
        ImageDraw.Draw(shadow),
        (156 * s, (156 + 8) * s),
        (356 * s, (356 + 8) * s),
        56 * s,
        (0x04, 0x06, 0x0A, 165),
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(radius=10 * s))
    # Clip shadow inside tile
    shadow_alpha = ImageChops.multiply(shadow.getchannel("A"), tile_mask)
    shadow.putalpha(shadow_alpha)
    canvas = Image.alpha_composite(canvas, shadow)

    # 5. Primary NEXUS Cobalt diagonal bridge
    bridge_mask = Image.new("L", (master_size, master_size), 0)
    draw_capsule(
        ImageDraw.Draw(bridge_mask),
        (156 * s, 156 * s),
        (356 * s, 356 * s),
        54 * s,
        255,
    )
    bridge_grad = make_diagonal_gradient(
        master_size,
        (144 * s, 144 * s),
        (368 * s, 368 * s),
        [
            (0.0, (0x60, 0xA5, 0xFA)),
            (0.48, (0x3B, 0x82, 0xF6)),
            (1.0, (0x25, 0x63, 0xEB)),
        ],
    )
    bridge_layer = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    bridge_layer.paste(bridge_grad, (0, 0), bridge_mask)
    canvas = Image.alpha_composite(canvas, bridge_layer)

    # 6. Machined convergence pivot nodes
    pivots = Image.new("RGBA", (master_size, master_size), (0, 0, 0, 0))
    p_draw = ImageDraw.Draw(pivots)
    for px_c, py_c in [(156 * s, 156 * s), (356 * s, 356 * s)]:
        r = 10.5 * s
        p_draw.ellipse(
            (px_c - r, py_c - r, px_c + r, py_c + r),
            fill=(0x0F, 0x13, 0x1B, 255),
            outline=(255, 255, 255, 56),
            width=max(1, round(1.5 * s)),
        )
    canvas = Image.alpha_composite(canvas, pivots)

    return canvas


def render_png_bytes_rsvg(svg_path: Path, size: int) -> bytes:
    """Render exact-size RGBA PNG bytes directly from SVG via rsvg-convert."""
    rsvg = shutil.which("rsvg-convert")
    if not rsvg:
        raise RuntimeError("rsvg-convert is not available on PATH.")
    proc = subprocess.run(
        [rsvg, "-w", str(size), "-h", str(size), "-f", "png", str(svg_path)],
        check=True,
        capture_output=True,
    )
    return proc.stdout


def build_ico_from_pngs(png_map: Dict[int, bytes], sizes: Iterable[int]) -> bytes:
    """Pack PNG-encoded RGBA frames into a standard multi-resolution ICO binary."""
    entries: List[Tuple[int, bytes]] = [(sz, png_map[sz]) for sz in sizes]
    header = struct.pack("<HHH", 0, 1, len(entries))
    offset = 6 + 16 * len(entries)
    dir_entries = bytearray()
    payload = bytearray()
    for sz, data in entries:
        dim = 0 if sz >= 256 else sz
        dir_entries.extend(
            struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        )
        payload.extend(data)
        offset += len(data)
    return header + bytes(dir_entries) + bytes(payload)


def parse_png_dimensions(data: bytes) -> Tuple[int, int]:
    if len(data) < 24 or not data.startswith(PNG_MAGIC) or data[12:16] != b"IHDR":
        raise ValueError("Invalid PNG header")
    width, height = struct.unpack(">II", data[16:24])
    return width, height


def verify_ico_binary(data: bytes, expected_sizes: List[int]) -> List[int]:
    if len(data) < 6 or not data.startswith(ICO_MAGIC):
        raise ValueError("Invalid ICO header")
    count = struct.unpack("<H", data[4:6])[0]
    if count != len(expected_sizes):
        raise ValueError(f"Expected {len(expected_sizes)} ICO entries, found {count}")
    found_sizes: List[int] = []
    for i in range(count):
        off = 6 + i * 16
        w, h, _cc, _res, _planes, _bpp, size_bytes, data_off = struct.unpack(
            "<BBBBHHII", data[off : off + 16]
        )
        dim_w = 256 if w == 0 else w
        dim_h = 256 if h == 0 else h
        if dim_w != dim_h:
            raise ValueError(f"Non-square ICO frame {dim_w}x{dim_h}")
        if data_off + size_bytes > len(data):
            raise ValueError(f"Truncated ICO frame at index {i}")
        found_sizes.append(dim_w)
    if found_sizes != expected_sizes:
        raise ValueError(f"ICO sizes mismatch: {found_sizes} != {expected_sizes}")
    return found_sizes


def generate_icons(svg_path: Path, out_dir: Path, renderer: str = "auto") -> str:
    """Generate all PNG and ICO assets into out_dir; returns renderer used."""
    out_dir.mkdir(parents=True, exist_ok=True)
    needed_sizes = sorted({sz for _, sz in PNG_TARGETS} | set(ICO_SIZES))

    has_rsvg = shutil.which("rsvg-convert") is not None and svg_path.is_file()
    if renderer == "auto":
        chosen = "rsvg" if has_rsvg else ("pillow" if HAS_PILLOW else "none")
    else:
        chosen = renderer

    if chosen == "none":
        raise RuntimeError(
            "Neither rsvg-convert (with valid SVG) nor Pillow is available."
        )

    png_by_size: Dict[int, bytes] = {}
    if chosen == "rsvg":
        for sz in needed_sizes:
            png_by_size[sz] = render_png_bytes_rsvg(svg_path, sz)
    elif chosen == "pillow":
        master = render_master_pillow(1024)
        for sz in needed_sizes:
            resized = master.resize((sz, sz), Image.Resampling.LANCZOS)
            buf = io.BytesIO()
            resized.save(buf, format="PNG", optimize=True)
            png_by_size[sz] = buf.getvalue()
    else:
        raise ValueError(f"Unsupported renderer: {chosen}")

    # Write PNG files and verify dimensions
    for filename, sz in PNG_TARGETS:
        raw = png_by_size[sz]
        w, h = parse_png_dimensions(raw)
        if (w, h) != (sz, sz):
            raise ValueError(f"{filename}: expected {sz}x{sz}, got {w}x{h}")
        (out_dir / filename).write_bytes(raw)

    # Build and verify multi-resolution ICO
    ico_bytes = build_ico_from_pngs(png_by_size, ICO_SIZES)
    verify_ico_binary(ico_bytes, ICO_SIZES)
    (out_dir / "icon.ico").write_bytes(ico_bytes)

    return chosen


def main() -> int:
    root = repo_root()
    parser = argparse.ArgumentParser(
        description="Generate Project NEXUS PNG and ICO application icons."
    )
    parser.add_argument(
        "--svg",
        type=Path,
        default=root / "assets" / "branding" / "nexus-icon.svg",
        help="Source SVG icon path (default: assets/branding/nexus-icon.svg)",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=root / "assets" / "branding" / "icons",
        help="Output directory for generated icons (default: assets/branding/icons)",
    )
    parser.add_argument(
        "--renderer",
        choices=("auto", "rsvg", "pillow"),
        default="auto",
        help="Rendering backend (default: auto)",
    )
    args = parser.parse_args()

    used = generate_icons(args.svg, args.out, args.renderer)
    print(f"Generated NEXUS icons in {args.out} using renderer={used}:")
    for filename, sz in PNG_TARGETS:
        p = args.out / filename
        print(f"  - {filename:<16} {sz}x{sz} ({p.stat().st_size:,} bytes)")
    ico_p = args.out / "icon.ico"
    print(
        f"  - {'icon.ico':<16} {','.join(str(x) for x in ICO_SIZES)} ({ico_p.stat().st_size:,} bytes)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())

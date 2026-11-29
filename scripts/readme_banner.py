#!/usr/bin/env python3
"""Build the README banner: every component preview in a grid around the logo.

    python3 scripts/readme_banner.py --record   # record without the pointer, then build
    python3 scripts/readme_banner.py            # build from target/banner-captures

Recording needs an offscreen GPU. Building needs ffmpeg and rsvg-convert.
"""

import argparse
import json
import math
import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CAPTURES = ROOT / "target" / "banner-captures"
OUTPUT = ROOT / "docs" / "images" / "blinc-components.gif"

COLUMNS = 11
CELL_W, CELL_H = 154, 88
GAP = 8
# The cells the logo takes at the middle of the grid.
LOGO_COLUMNS, LOGO_ROWS = 3, 2
# One loop; `capture-banner` records as many frames at the same rate.
FRAMES = 96
FPS = "50/3"
BACKGROUND = "0a0c14"
# The least part of a preview's width a tile shows, so that small components are not blown up.
MIN_SHOWN = 0.55
# Component previews the banner leaves out.
EXCLUDED = {"notch"}
# A preview that takes two cells, which fills the last row.
WIDE = "waveform"


def run(*command, **kwargs):
    return subprocess.run(command, check=True, **kwargs)


def record():
    cargo = ["cargo", "run", "--locked", "-p", "blinc_component_demos", "--features", "capture"]
    env = dict(os.environ, BLINC_RECORD_WITHOUT_ANNOTATIONS="1")
    for binary in ("capture-components", "capture-banner"):
        run(*cargo, "--bin", binary, "--", str(CAPTURES), cwd=ROOT, env=env)


def fixtures():
    catalog = json.loads((ROOT / "web" / "components" / "catalog.json").read_text())
    for component in catalog["components"]:
        yield component["slug"]
        for example in component.get("examples") or []:
            yield example["slug"]


def probe(path):
    """Width, height and frame count of a recording."""
    out = run(
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-count_frames",
        "-show_entries", "stream=width,height,nb_read_frames", "-of", "json", str(path),
        capture_output=True, text=True,
    ).stdout
    stream = json.loads(out)["streams"][0]
    return stream["width"], stream["height"], int(stream["nb_read_frames"])


def background(path):
    pixel = run(
        "ffmpeg", "-v", "error", "-i", str(path), "-frames:v", "1",
        "-vf", "format=rgb24,crop=1:1:0:0", "-f", "rawvideo", "-",
        capture_output=True,
    ).stdout
    return tuple(pixel[:3])


def content_box(path, color):
    """The box that holds everything differing from the background, over all frames."""
    r, g, b = color
    difference = (
        f"format=rgb24,lutrgb=r='abs(val-{r})':g='abs(val-{g})':b='abs(val-{b})',"
        "format=gray,bbox=min_val=12"
    )
    log = run(
        "ffmpeg", "-hide_banner", "-i", str(path), "-vf", difference, "-f", "null", "-",
        capture_output=True, text=True,
    ).stderr
    boxes = [
        tuple(map(int, found))
        for found in re.findall(r"x1:(\d+) x2:(\d+) y1:(\d+) y2:(\d+)", log)
    ]
    if not boxes:
        raise SystemExit(f"{path}: nothing but background")
    return (
        min(x1 for x1, _, _, _ in boxes),
        max(x2 for _, x2, _, _ in boxes),
        min(y1 for _, _, y1, _ in boxes),
        max(y2 for _, _, _, y2 in boxes),
    )


def shown_region(width, height, box, tile_w):
    """The part of a preview a tile shows: the content with a margin, in the tile's shape.

    It stays inside the preview where it fits, and reaches past it over background where not.
    """
    x1, x2, y1, y2 = box
    margin = width * 0.04
    shape = tile_w / CELL_H
    w = max(x2 - x1 + 2 * margin, (y2 - y1 + 2 * margin) * shape, width * MIN_SHOWN)
    h = w / shape

    def place(centre, size, limit):
        start = centre - size / 2
        if size <= limit:
            return min(max(start, 0), limit - size)
        return (limit - size) / 2

    x = place((x1 + x2) / 2, w, width)
    y = place((y1 + y2) / 2, h, height)
    return round(x), round(y), round(w), round(h)


def lay_out(spans):
    """Each tile's left, top and width, row by row around the logo, the logo's box, and the
    banner's size.

    `spans` is the number of cells each tile takes.
    """
    rows = math.ceil((sum(spans) + LOGO_COLUMNS * LOGO_ROWS) / COLUMNS)
    # Whole cells: dead centre when the spare rows and columns are both even.
    logo_rows = range((rows - LOGO_ROWS) // 2, (rows - LOGO_ROWS) // 2 + LOGO_ROWS)
    first = (COLUMNS - LOGO_COLUMNS) // 2
    logo_columns = range(first, first + LOGO_COLUMNS)
    free = [
        (row, column)
        for row in range(rows)
        for column in range(COLUMNS)
        if not (row in logo_rows and column in logo_columns)
    ]
    tiles, used = [], 0
    for span in spans:
        row, column = free[used]
        # A wide tile needs its cells side by side, clear of the logo and the row's end.
        if free[used + span - 1] != (row, column + span - 1):
            raise SystemExit("a wide tile does not fit in its row")
        left, top = GAP + column * (CELL_W + GAP), GAP + row * (CELL_H + GAP)
        tiles.append((left, top, span * (CELL_W + GAP) - GAP))
        used += span
    logo = (
        GAP + logo_columns.start * (CELL_W + GAP),
        GAP + logo_rows.start * (CELL_H + GAP),
        LOGO_COLUMNS * (CELL_W + GAP) - GAP,
        LOGO_ROWS * (CELL_H + GAP) - GAP,
    )
    size = (GAP + COLUMNS * (CELL_W + GAP), GAP + rows * (CELL_H + GAP))
    return tiles, logo, size


def frame_overlay(tiles, logo_box, size, directory):
    """The picture laid over the grid: rounded tile edges and the logo."""
    width, height = size

    def rounded(x, y, w, h, r=7):
        return (
            f"M{x + r},{y}h{w - 2 * r}a{r},{r} 0 0 1 {r},{r}v{h - 2 * r}"
            f"a{r},{r} 0 0 1 -{r},{r}h-{w - 2 * r}a{r},{r} 0 0 1 -{r},-{r}"
            f"v-{h - 2 * r}a{r},{r} 0 0 1 {r},-{r}z"
        )

    outlines = "".join(rounded(x, y, w, CELL_H) for x, y, w in tiles)
    logo = (ROOT / "web" / "assets" / "blinc_logo.svg").read_text()
    view = re.search(r'viewBox="([^"]+)"', logo).group(1)
    paths = logo[logo.index(">", logo.index("<svg")) + 1 : logo.rindex("</svg>")]
    _, _, view_w, view_h = map(float, view.split())
    block_x, block_y, block_w, block_h = logo_box
    logo_w = block_w * 0.74
    logo_h = logo_w * view_h / view_w
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
        f'<path fill="#{BACKGROUND}" fill-rule="evenodd" '
        f'd="M0,0H{width}V{height}H0z{outlines}"/>'
        f'<path fill="none" stroke="#ffffff" stroke-opacity="0.10" d="{outlines}"/>'
        f'<svg x="{block_x + (block_w - logo_w) / 2}" y="{block_y + (block_h - logo_h) / 2}" '
        f'width="{logo_w}" height="{logo_h}" viewBox="{view}">{paths}</svg></svg>'
    )
    (directory / "frame.svg").write_text(svg)
    run("rsvg-convert", str(directory / "frame.svg"), "-o", str(directory / "frame.png"))
    return directory / "frame.png"


def build(output):
    slugs = [slug for slug in fixtures() if slug not in EXCLUDED]
    slugs.sort(key=lambda slug: slug == WIDE)
    tiles, logo, (width, height) = lay_out([2 if slug == WIDE else 1 for slug in slugs])
    inputs, chains = [], []
    for index, slug in enumerate(slugs):
        path = CAPTURES / slug / "preview.gif"
        if not path.is_file():
            raise SystemExit(f"{path} is missing: run with --record")
        w, h, frames = probe(path)
        color = background(path)
        tile_w = tiles[index][2]
        x, y, shown_w, shown_h = shown_region(w, h, content_box(path, color), tile_w)
        pad = max(w, h)
        hex_color = "".join(f"{c:02x}" for c in color)
        chain = (
            f"[{index}:v]format=rgb24,"
            f"pad={w + 2 * pad}:{h + 2 * pad}:{pad}:{pad}:color=0x{hex_color},"
            f"crop={shown_w}:{shown_h}:{x + pad}:{y + pad},"
            f"scale={tile_w}:{CELL_H}:flags=lanczos,setsar=1,fps={FPS},"
        )
        if FRAMES % frames == 0:
            # Tiles start at different points of their loops, so they do not move as one.
            start = index * 37 % frames
            inputs += ["-ignore_loop", "0", "-i", str(path)]
            chain += f"trim=start_frame={start}:end_frame={start + FRAMES},"
        else:
            # A recording that does not divide the loop plays once and holds its last frame.
            inputs += ["-i", str(path)]
            chain += f"tpad=stop_mode=clone:stop={FRAMES},trim=end_frame={FRAMES},"
        chains.append(chain + f"setpts=PTS-STARTPTS[v{index}]")

    output.parent.mkdir(parents=True, exist_ok=True)
    overlay = frame_overlay(tiles, logo, (width, height), CAPTURES)
    inputs += ["-i", str(overlay)]
    layout = "|".join(f"{x}_{y}" for x, y, _ in tiles)
    streams = "".join(f"[v{i}]" for i in range(len(slugs)))
    chains.append(
        f"{streams}xstack=inputs={len(slugs)}:layout={layout}:fill=0x{BACKGROUND},"
        f"pad={width}:{height}:0:0:color=0x{BACKGROUND}[grid]"
    )
    chains.append(
        f"[grid][{len(slugs)}:v]overlay=0:0:format=rgb,split[a][b];"
        "[a]palettegen=max_colors=224:stats_mode=full[palette];"
        "[b][palette]paletteuse=dither=none:diff_mode=rectangle"
    )
    graph = CAPTURES / "banner.filter"
    graph.write_text(";\n".join(chains))
    run(
        "ffmpeg", "-v", "error", "-y", *inputs,
        "-filter_complex_script", str(graph),
        "-frames:v", str(FRAMES), "-loop", "0", str(output),
    )
    print(f"{output}: {width}x{height}, {FRAMES} frames, {output.stat().st_size / 1e6:.1f} MB")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--record", action="store_true", help="record the previews first")
    parser.add_argument("--output", type=Path, default=OUTPUT)
    args = parser.parse_args()
    if args.record:
        record()
    build(args.output)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Draw docs/banner.svg and docs/themes.svg from the bundled themes.

Usage: python3 -I tools/art.py
"""
import pathlib, re

ROOT = pathlib.Path(__file__).resolve().parent.parent
FONT = "ui-monospace,SFMono-Regular,Menlo,Consolas,monospace"
themes = []
for p in sorted((ROOT / "data/themes").glob("*.toml")):
    themes.append(dict(re.findall(r'^(\w+) = "([^"]+)"', p.read_text(), re.M)))

# ---- banner: the name types itself, with one slip that gets fixed.
BG, TEXT, DIM, ACCENT, ERROR = "#1c1614", "#f2e3d3", "#7d675a", "#ff9b54", "#ef476f"
W, H, DUR, CW = 860, 230, 6.0, 62
def on(a, b, body):
    """Visible from a to b seconds."""
    if b >= DUR:
        v, k = "hidden;visible", f"0;{a/DUR:.4f}"
    else:
        v, k = "hidden;visible;hidden", f"0;{a/DUR:.4f};{b/DUR:.4f}"
    return (f'<g visibility="hidden">{body}<animate attributeName="visibility" values="{v}" keyTimes="{k}" '
            f'dur="{DUR}s" calcMode="discrete" repeatCount="indefinite"/></g>')
x0 = (W - 6 * CW) / 2
def letter(i, c, color):
    return f'<text x="{x0 + i*CW}" y="128" fill="{color}" font-size="104" font-weight="700">{c}</text>'
out = [letter(i, c, DIM) for i, c in enumerate("clackr")]
# Letter, and when it lands.
typed = [(0, "c", .6), (1, "l", .78), (2, "a", .94), (3, "c", 1.1), (4, "k", 1.95), (5, "r", 2.12)]
for i, c, t in typed:
    cover = f'<rect x="{x0+i*CW-1}" y="44" width="{CW}" height="96" fill="{BG}"/>'
    out.append(on(t, DUR, cover + letter(i, c, TEXT)))
slip = f'<rect x="{x0+4*CW-1}" y="44" width="{CW}" height="96" fill="{BG}"/>'
out.append(on(1.28, 1.7, slip + letter(4, "j", ERROR)))
stops = [(0, 0), (.6, 1), (.78, 2), (.94, 3), (1.1, 4), (1.28, 5), (1.7, 4), (1.95, 5), (2.12, 6)]
xs = ";".join(str(x0 + c * CW) for _, c in stops)
ts = ";".join(f"{t/DUR:.4f}" for t, _ in stops)
out.append(f'<rect y="42" width="4" height="100" rx="2" fill="{ACCENT}" x="{x0+6*CW}">'
           f'<animate attributeName="x" values="{xs}" keyTimes="{ts}" dur="{DUR}s" calcMode="discrete" repeatCount="indefinite"/></rect>')
out.append(f'<text x="{W/2}" y="186" fill="{DIM}" font-size="19" text-anchor="middle">type faster. in your terminal. under a millisecond per key.</text>')
(ROOT / "docs/banner.svg").write_text(
    f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" role="img" aria-label="clackr: type faster, in your terminal">'
    f'<rect width="{W}" height="{H}" rx="14" fill="{BG}"/><g font-family="{FONT}">{"".join(out)}</g></svg>\n')

# ---- themes
COLS, TW, TH, GAP = 4, 206, 92, 12
rows = -(-len(themes) // COLS)
out = []
for n, t in enumerate(themes):
    x, y = (n % COLS) * (TW + GAP), (n // COLS) * (TH + GAP)
    out.append(
        f'<g transform="translate({x} {y})"><rect width="{TW}" height="{TH}" rx="9" fill="{t["bg"]}"/>'
        f'<text x="14" y="26" font-size="12" fill="{t["accent"]}">{t["name"]}</text>'
        f'<text x="14" y="53" font-size="15"><tspan fill="{t["text"]}">the quick </tspan><tspan fill="{t["error"]}">b</tspan>'
        f'<tspan fill="{t["dim"]}">rown fox</tspan></text>'
        f'<rect x="14" y="70" width="78" height="4" rx="2" fill="{t["accent"]}"/>'
        f'<rect x="96" y="70" width="96" height="4" rx="2" fill="{t["dim"]}"/></g>')
w, h = COLS * (TW + GAP) - GAP, rows * (TH + GAP) - GAP
(ROOT / "docs/themes.svg").write_text(
    f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" role="img" aria-label="The {len(themes)} bundled themes">'
    f'<g font-family="{FONT}">{"".join(out)}</g></svg>\n')
print(len(themes), "themes")

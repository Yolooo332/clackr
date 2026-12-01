#!/usr/bin/env python3
"""Record a short tour of the release build as an animated SVG.

Usage: python3 -I tools/record.py docs/demo.svg   (needs tmux)
Runs clackr in a private tmux server with empty settings, and offline.
"""
import html, os, pathlib, random, re, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/clackr"
W, H, CW, CH = 84, 22, 9, 19
BG, FG = "#1c1614", "#f2e3d3"
T = ["tmux", "-L", f"clackr-rec-{os.getpid()}", "-f", "/dev/null"]
frames = []  # (seconds, rows, cursor)
clock = [0.0]
rng = random.Random(4)

def tmux(*a):
    return subprocess.run([*T, *a], check=True, capture_output=True, text=True).stdout

def snap(hold):
    """Let the app settle, keep what it shows for `hold` seconds."""
    time.sleep(0.03)
    rows = parse(tmux("capture-pane", "-p", "-e", "-N").split("\n")[:H])
    x, y, on = tmux("display-message", "-p", "#{cursor_x} #{cursor_y} #{cursor_flag}").split()
    frames.append((clock[0], rows, (int(x), int(y)) if on == "1" else None))
    clock[0] += hold

def key(k, hold=0.09, literal=False):
    # A trailing semicolon would end the tmux command.
    tmux("send-keys", *(["-l"] if literal else []), "\;" if k == ";" else k)
    snap(hold)

def text(s, real):
    """Type in real time, so the speed shown is the speed seen."""
    for i, c in enumerate(s):
        t = time.time()
        if rng.random() < 0.02 and c.isalpha():
            key("q" if c != "q" else "w", 0.14, True)
            key("BSpace", 0.12)
        key("Space" if c == " " else c, 0, c != " ")
        left = real * rng.uniform(0.75, 1.3) - (time.time() - t)
        time.sleep(max(left, 0))
        clock[0] += time.time() - t

def plain():
    return [r.rstrip() for r in tmux("capture-pane", "-p").split("\n")[:H]]

def start(args, hold=1.4):
    tmux("respawn-pane", "-k", f"env {ENV} {BIN} {args}")
    time.sleep(0.4)
    snap(hold)

def command():
    """What is left to type on the current Breach line."""
    row = [r for r in plain() if r.endswith("↵")][-1]
    return re.split(r"[$#>] ", row.strip(), maxsplit=1)[1].rstrip("↵")

def follow(seconds):
    """Play Cadence for a while, starting each word as the marker gets to it."""
    began = last = time.time()
    played = None
    def look():
        nonlocal last
        snap(0)
        now = time.time()
        clock[0] += now - last
        last = now
    while time.time() - began < seconds:
        look()
        rows = plain()
        y = next((i for i, r in enumerate(rows) if "▼" in r), None)
        cursor = frames[-1][2]
        if y is None or not cursor or cursor[1] != y + 1:
            continue
        x, line = cursor[0], rows[y + 1]
        due = rows[y].index("▼") >= x and (x == 0 or line[x - 1] == " ")
        if due and line[x:x + 1].strip() and (x, line) != played:
            played = (x, line)
            for c in line[x:].split()[0] + " ":
                tmux("send-keys", *(["Space"] if c == " " else ["-l", c]))
                look()

def tour():
    start("words 10 --seed 11")
    lines = plain()
    top = next(i for i, l in enumerate(lines) if re.search(r"\b10\b.*\b25\b", l))
    words = " ".join(" ".join(lines[top + 1:top + 6]).split()[:10])
    text(words, 0.12)
    snap(2.2)
    start("breach easy paper_lantern --seed 6", 2.0)
    for _ in range(3):
        text(command(), 0.1)
        key("Enter", 0.8)
    snap(1.2)
    start("cadence normal paper_boats --set sound=off", 1.6)
    tmux("send-keys", "Space")
    follow(13)
    start("code python --seed 8")
    for row in [r for r in plain() if r.endswith("↵")][:3]:
        text(row.strip().rstrip("↵"), 0.11)
        key("Enter", 0.1)
    snap(0.8)
    start("--theme tidepool", 0.8)
    for _ in range(5):
        key("C-t", 0.7)

COLORS = {30: "#000", 31: "#c33", 32: "#3a3", 33: "#cc3", 34: "#36c", 35: "#c3c", 36: "#3cc", 37: "#ccc"}

def parse(rows):
    """Split captured rows into (column, text, fg, bg, bold, underline, dim).
    Colors carry over from one row to the next."""
    fg, bg, bold, rev, under, dim = None, None, False, False, False, False
    result = []
    for row in rows:
        out, col = [], 0
        for part in re.split(r"(\x1b\[[0-9;:]*m)", row):
            m = re.fullmatch(r"\x1b\[([0-9;:]*)m", part)
            if not m:
                if part:
                    a, b = (bg or BG, fg or FG) if rev else (fg, bg)
                    out.append((col, part, a, b, bold, under, dim))
                    col += len(part)
                continue
            n = [int(x or 0) for x in re.split("[;:]", m.group(1) or "0")]
            while n:
                c = n.pop(0)
                if c == 0: fg, bg, bold, rev, under, dim = None, None, False, False, False, False
                elif c == 1: bold = True
                elif c == 2: dim = True
                elif c == 22: bold = dim = False
                elif c == 4: under = True
                elif c == 24: under = False
                elif c == 7: rev = True
                elif c == 27: rev = False
                elif c in (38, 48, 58):
                    if n and n[0] == 2 and len(n) >= 4:
                        v = "#%02x%02x%02x" % tuple(n[1:4]); del n[:4]
                    elif n and n[0] == 5: v = FG; del n[:2]
                    else: break
                    if c == 38: fg = v
                    elif c == 48: bg = v
                elif c == 39: fg = None
                elif c == 49: bg = None
                elif c in COLORS: fg = COLORS[c]
        result.append(tuple(out))
    return result

def ground(rows):
    return rows[0][0][3] if rows and rows[0] and rows[0][0][3] else BG

def draw(row, y, under_all):
    out = []
    base = y * CH
    for col, s, fg, bg, bold, under, dim in row:
        if bg and bg != under_all:
            out.append(f'<rect x="{col*CW}" y="{base}" width="{len(s)*CW+.5}" height="{CH+.5}" fill="{bg}"/>')
        # One piece per stretch without gaps, so columns stay where they are.
        for m in re.finditer(r"\S+(?: \S+)*", s):
            t = m.group()
            a = ' font-weight="bold"' if bold else ""
            a += ' text-decoration="underline"' if under else ""
            a += ' opacity=".6"' if dim else ""
            out.append(f'<text x="{(col+m.start())*CW}" y="{base+14}" textLength="{len(t)*CW}" fill="{fg or FG}"{a}>{html.escape(t)}</text>')
    return "".join(out)

def svg():
    total = clock[0]
    out = []
    def timed(body, a, b):
        if not body: return
        ka, kb = a / total, min(b / total, 1)
        if a == 0 and kb >= 1: out.append(f"<g>{body}</g>"); return
        # Visible from a to b.
        if a == 0: v, k = "visible;hidden", f"0;{kb:.5f}"
        elif kb >= 1: v, k = "hidden;visible", f"0;{ka:.5f}"
        else: v, k = "hidden;visible;hidden", f"0;{ka:.5f};{kb:.5f}"
        first = "visible" if a == 0 else "hidden"
        out.append(f'<g visibility="{first}">{body}<animate attributeName="visibility" values="{v}" keyTimes="{k}" dur="{total:.2f}s" calcMode="discrete" repeatCount="indefinite"/></g>')
    times = [f[0] for f in frames] + [total]
    w, h = W * CW, H * CH
    def spans(of):
        a = 0
        for i in range(1, len(frames) + 1):
            if i == len(frames) or of(frames[i]) != of(frames[a]):
                yield of(frames[a]), times[a], times[i]
                a = i
    for bg, a, b in spans(lambda f: ground(f[1])):
        if bg != BG:
            timed(f'<rect x="-14" y="-14" width="{w+28}" height="{h+28}" rx="10" fill="{bg}"/>', a, b)
    for y in range(H):
        for (row, bg), a, b in spans(lambda f: (f[1][y] if y < len(f[1]) else (), ground(f[1]))):
            timed(draw(row, y, bg), a, b)
    a = 0
    for i in range(1, len(frames) + 1):
        if i == len(frames) or frames[i][2] != frames[a][2]:
            if frames[a][2]:
                x, y = frames[a][2]
                timed(f'<rect x="{x*CW}" y="{y*CH}" width="2" height="{CH}" fill="#ff9b54"/>', times[a], times[i])
            a = i
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="-14 -14 {w+28} {h+28}" width="{w+28}" role="img" '
            f'aria-label="clackr: a words test, a Breach mission, Cadence, Python code and themes">'
            f'<rect x="-14" y="-14" width="{w+28}" height="{h+28}" rx="10" fill="{BG}"/>'
            f'<g font-family="ui-monospace,SFMono-Regular,Menlo,Consolas,monospace" font-size="15" xml:space="preserve">'
            + "".join(out) + "</g></svg>\n")

with tempfile.TemporaryDirectory() as d:
    ENV = f"-i PATH=/usr/bin:/bin HOME={d} TERM=tmux-256color COLORTERM=truecolor LC_ALL=en_US.UTF-8"
    tmux("new-session", "-d", "-x", str(W), "-y", str(H), "sleep 1000")
    tmux("set", "-g", "status", "off")
    tmux("set", "-g", "remain-on-exit", "on")
    try:
        tour()
    finally:
        subprocess.run([*T, "kill-server"])
pathlib.Path(sys.argv[1]).write_text(svg())
print(f"{len(frames)} frames, {clock[0]:.0f} s")

"""End-to-end check on Windows, in a real pseudo console.

Usage: python tools/e2e_windows.py target/release/clackr.exe
Needs: pip install pywinpty pyte
"""
import os, re, sys, tempfile, threading, time
import pyte
from winpty import PtyProcess

BIN = os.path.abspath(sys.argv[1])
fails = 0

class Run:
    def __init__(self, args, env=None, cmd=None):
        self.dir = tempfile.mkdtemp()
        e = {**os.environ, "APPDATA": self.dir + "\\r", "LOCALAPPDATA": self.dir + "\\l"}
        for k in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "TERM", "NO_COLOR"):
            e.pop(k, None)
        e.update(env or {})
        self.screen = pyte.Screen(100, 24)
        self.stream = pyte.Stream(self.screen)
        self.raw = ""
        self.p = PtyProcess.spawn(cmd or [BIN, *args.split()], dimensions=(24, 100), env=e)
        threading.Thread(target=self.pump, daemon=True).start()

    def pump(self):
        try:
            while True:
                s = self.p.read(65536)
                self.raw += s
                # pyte does not know private sequences such as CSI > or CSI <.
                self.stream.feed(re.sub(r"\x1b\[[<>=][0-9;]*[a-z]", "", s))
        except EOFError:
            pass

    def text(self):
        return "\n".join(l.rstrip() for l in self.screen.display)

    def keys(self, s, pause=0.02):
        for c in s:
            self.p.write(c)
            time.sleep(pause)

    def want(self, what, pattern, secs=8):
        global fails
        end = time.time() + secs
        while time.time() < end:
            if re.search(pattern, self.text()):
                print("ok   ", what)
                return
            time.sleep(0.05)
        fails += 1
        print(f"FAIL  {what} (no /{pattern}/)\n{self.text()}")

    def ends(self, what, code=0):
        global fails
        end = time.time() + 8
        while self.p.isalive() and time.time() < end:
            time.sleep(0.05)
        if not self.p.isalive() and self.p.exitstatus == code:
            print("ok   ", what)
        else:
            fails += 1
            print(f"FAIL  {what} alive={self.p.isalive()} exit={self.p.exitstatus}\n{self.text()}")
            self.p.terminate(force=True)

def check(what, ok, more=""):
    global fails
    print("ok   " if ok else "FAIL ", what, "" if ok else more)
    fails += not ok

r = Run("words 10 --seed 42")
r.want("start screen", r"clackr +ember")
check("truecolor without COLORTERM", "48;2;28;22;20" in r.raw, repr(r.raw[:300]))
# Below the menu, which the length choices mark.
rows = r.text().split("\n")
top = next(i for i, l in enumerate(rows) if re.search(r"10 *25 *50", l))
words = " ".join(" ".join(rows[top + 1:top + 6]).split()[:10])
r.keys(words, 0.03)
r.want("perfect run shows results", r"accuracy +100.0%")
r.keys("r")
r.want("repeat keeps the words", " ".join(words.split()[:4]))
r.keys("zzz")
r.keys("\x7f\x7f\x7f")
r.keys("\t")
r.want("tab starts over", r"10 *25 *50")
r.keys("\x13")
r.want("ctrl+s opens settings", "What kind of test to run")
r.keys("\x1b"); time.sleep(0.4)
r.keys("\x14")
r.want("ctrl+t changes the theme", r"clackr +(?!ember)\w+")
r.keys("\x03")
r.ends("ctrl+c leaves cleanly")
hist = os.path.join(r.dir, "l", "clackr", "data", "history.jsonl")
check("history is kept in LOCALAPPDATA", os.path.exists(hist) and open(hist).read().count("\n") == 1)
check("settings are kept in APPDATA", os.path.exists(os.path.join(r.dir, "r", "clackr", "config.toml")))

r = Run("code python --seed 8")
r.want("code with line ends", "↵")
line = next(l for l in r.text().split("\n") if l.endswith("↵")).strip().rstrip("↵")
r.keys(line + "\r")
r.want("a typed line", r"\d+/\d+")
r.keys("\x03")
r.ends("code leaves cleanly")

r = Run("breach easy paper_lantern --seed 6")
r.want("breach", "Paper Lantern")
for _ in range(3):
    time.sleep(0.3)
    row = [l for l in r.text().split("\n") if l.endswith("↵")][-1]
    r.keys(re.split(r"[$#>] ", row.strip(), maxsplit=1)[1].rstrip("↵") + "\r")
r.want("breach moves on", r"trace.* 3/\d+")
r.keys("\x03")
r.ends("breach leaves cleanly")

f = os.path.join(tempfile.mkdtemp(), "t.txt")
open(f, "wb").write("când vine\r\nșapte, “hello”\r\n".encode())
r = Run(f"custom {f}")
r.want("a file with Windows line ends, without diacritics", 'cand vine.*sapte, "hello"|cand vine')
check("no stray characters", not re.search(r"[ăâîșț\r]", r.text()))
r.keys("\x03")
r.ends("custom leaves cleanly")

bat = f[:-3] + "bat"
open(bat, "w").write(f'@type "{f}" | "{BIN}" custom -\n')
r = Run("", cmd=["cmd.exe", "/d", "/c", bat])
r.want("piped text", "cand vine")
r.keys("cand")
r.want("keys work after a pipe", r"\d+/\d+")
r.keys("\x03")
r.ends("pipe leaves cleanly")

r = Run("time 15", env={"NO_COLOR": "1"})
r.want("NO_COLOR starts", "clackr")
check("NO_COLOR sends no colors", not re.search(r"\x1b\[[0-9;]*[34]8;", r.raw), repr(r.raw[:700]))
r.keys("\x03")
r.ends("NO_COLOR leaves cleanly")

r = Run("", env={"CLACKR_PANIC": "1"})
r.ends("a crash ends with an error", 101)
check("a crash leaves the alternate screen", "\x1b[?1049l" in r.raw)

print(f"{fails} failed" if fails else "all passed")
sys.exit(bool(fails))

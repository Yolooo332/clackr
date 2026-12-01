<p align="center"><img src="docs/banner.svg" alt="clackr" width="860"></p>

<p align="center">
  <b>A typing trainer that lives in your terminal and answers before you notice.</b><br>
  Hack a network, type to the beat, or just get faster at prose and code.
</p>

<p align="center">
  macOS, Linux and Windows &nbsp;·&nbsp; one binary under 4 MB &nbsp;·&nbsp; no account, no telemetry &nbsp;·&nbsp; MIT
</p>

<p align="center"><img src="docs/demo.svg" alt="A words test, a Breach mission, Cadence, Python code and themes" width="784"></p>

## Try it

macOS and Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/Yolooo332/clackr/main/install.sh | sh
clackr
```

With Homebrew: `brew install yolooo332/tap/clackr`. With Rust: `cargo install --locked clackr`

Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/Yolooo332/clackr/main/install.ps1 | iex
clackr
```

That's it: no setup, no config, you are in. The installer downloads the latest release, checks its SHA-256 and writes
one file, in a folder on your `PATH` (on Windows it adds that folder for you). To remove clackr, delete that file.
You can read [`install.sh`](install.sh) and [`install.ps1`](install.ps1) first, or pick a file from
[Releases](https://github.com/Yolooo332/clackr/releases).

<details>
<summary>Build it yourself</summary>

Needs [Rust](https://rustup.rs) 1.89 or newer.

```sh
git clone https://github.com/Yolooo332/clackr && clackr/install.sh
```

On Windows: `powershell -ExecutionPolicy Bypass -File clackr\install.ps1`
</details>

Just start typing. `↑↓` picks a mode, `←→` its length, topic, language or level, and `Tab` gives you a new test.
Got 60 seconds? `clackr time 60`. Feeling brave? `clackr breach hard`.

## Nine ways to play

| | | |
|---|---|---|
| **time** | As many words as you can before the clock runs out | `clackr time 60` |
| **words** | A fixed number, as fast as you can | `clackr words 50` |
| **quote** | Passages from classic books | `clackr quote long` |
| **web** | Real paragraphs on 18 topics, from Wikipedia | `clackr web space` |
| **code** | Rust, Python, TypeScript, Go, C, Java, Bash, SQL | `clackr code rust` |
| **breach** | Break through a made-up network before you are traced | `clackr breach` |
| **cadence** | Type verse on the beat of the music | `clackr cadence` |
| **zen** | No target. Just type | `clackr zen` |
| **custom** | Your own text: a file, a pipe or a paste | `clackr custom notes.txt` |

### Breach: the terminal *is* the game

```text
trace ━━━━━━──────────  34%   4/12   61 wpm

scan   See which ports are open at 198.51.100.35

wren@nest:~$ dig +short basalt.sallowe.test
198.51.100.35
wren@nest:~$ nmap -Pn -p 1-9000 198.51.100.35
```

You have a shell, a goal and a trace that climbs with every second and every typo. Each command's output
reveals what the next one needs. Clean commands push the trace back, and streaks push harder. Hit 100%
and you are caught; get out and you are ranked from **D** to **S**.

Six missions, three levels, new names and addresses every time. Send a friend your seed and you both play
the same one: `clackr breach hard night_ferry --seed 123`.

<sub>Nothing is ever run. Every address is private or reserved for documentation, and every host is under `.test`.</sub>

### Cadence: typing with rhythm

```text
12/69   58 wpm                                        tight   x9   ● · · ·
       ▼
golden is the sand
it flows along for ever
```

The line stays still and a marker sweeps over it. Start each word as the marker reaches it: the first letter
is timed, the rest only has to be right. The music moves on whatever happens, and the results tell you if you
rush or drag.

Five tracks of original music under classic verse, and a metronome for plain practice. `clackr cadence hard
kiln_light` if you dare. To play your own music, put `NAME.mp3` or `NAME.wav` and its timed lyrics `NAME.lrc`
in `~/.config/clackr/songs/`, then `clackr cadence normal NAME`. If sound reaches you late (Bluetooth does that), press
`o` after a run and clackr makes up for it.

### Code that feels like your editor

Enter ends a line, the indent fills itself in (or use Tab, with `auto_indent = off`), and untyped code waits in
muted syntax colors that light up as you reach it.

## Fast is the feature

| 200×60 terminal | Budget | Measured |
|---|---|---|
| Key press to finished frame, 99th percentile | 1 ms | **0.12 to 0.15 ms** |
| Launch to first frame | 10 ms | **under 3 ms** |
| Frames drawn while you are idle | 0 | **0** |
| Binary | 5 MB | **3 MB** (3.7 MB on x64 Linux and Windows) |

Measured on an Apple silicon Mac (the Linux and Windows machines tried stay under 0.5 ms), from reading the key to handing the frame to the terminal; your terminal and
screen add their own time. Run `clackr --bench-latency` on yours.

The typing engine handles a key without allocating memory, only changed cells are sent, frames are synchronized
where your terminal supports it, and the caret is your terminal's own.

## Make it yours

<p align="center"><img src="docs/themes.svg" alt="The 20 bundled themes" width="760"></p>

20 original themes plus your terminal's own colors. `Ctrl+T` flips through them.

Over 40 settings: strict modes, blind mode, stop on error, pace caret, tape, live speed, minimum
speed, units, caret shapes and more. `Ctrl+S` opens them, `Ctrl+P` finds anything, and `Ctrl+R` shows
your history and personal bests.

Drop files into `~/.config/clackr/` (`%APPDATA%\clackr\` on Windows) and they show up in the app:

| Folder | What | Format |
|---|---|---|
| `themes/NAME.toml` | Colors | copy one from [`data/themes`](data/themes) |
| `words/NAME.txt` | Word list | one word per line |
| `code/NAME.txt` | Code | any source file; `=== title` lines split it |
| `breach/NAME.toml` | Mission | see [`data/breach`](data/breach) and [`missions.rs`](src/content/missions.rs) for values in braces |
| `cadence/NAME.toml` | Track | copy one from [`data/cadence`](data/cadence) |
| `songs/NAME.lrc` | Timed lyrics | `[01:02.50]line`, with `NAME.mp3` or `NAME.wav` next to it |

Romanian text is shown without diacritics (a, i, s, t), wherever it comes from.

## Private by default

Your results stay in `~/.local/share/clackr/history.jsonl` (`%LOCALAPPDATA%\clackr\data\` on Windows). Only **web** mode uses the network: it fetches
paragraphs from Wikipedia in the background, at most one request every 10 seconds, and caches them. A test
never waits for it. Turn it off with `offline = on`, or build with `--no-default-features`.

Wikipedia text is CC BY-SA 4.0 and shown with its article link; clackr simplifies punctuation and drops some asides.

## More

```sh
clackr --help
clackr --settings              # every setting and its value
clackr --man | man -l -        # the manual (Linux; on macOS: clackr --man | mandoc | less)
clackr --completions zsh       # or bash, fish
```

What's next, including **races with a lobby code**: [ROADMAP](ROADMAP.md).

<details>
<summary>Working on it</summary>

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release && tools/e2e.sh    # needs tmux
python tools/e2e_windows.py target/release/clackr.exe    # on Windows: pip install pywinpty pyte
LIVE=1 tools/e2e.sh                      # also a few real requests to Wikipedia
python3 -I tools/check_code.py           # compile the code snippets
python3 -I tools/record.py docs/demo.svg # record the tour above
cargo bench
```

A new mode is one file in `src/modes` and one line in its `REGISTRY`. Commands shown by any mode are only text
to type: clippy rejects `std::process::Command`. [Contributing](CONTRIBUTING.md), [releasing](docs/RELEASING.md).
</details>

MIT. Where the bundled data comes from: [`data/SOURCES.md`](data/SOURCES.md).

#!/bin/sh
# End-to-end check in tmux. Usage: tools/e2e.sh [path-to-clackr]
set -u
BIN=${1:-target/release/clackr}
BIN=$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")
S=clackr-e2e-$$
CFG=$(mktemp -d)
T="tmux -L $S -f /dev/null"
fails=0
trap '$T kill-server 2>/dev/null; rm -rf "$CFG"' EXIT
$T new-session -d -x 100 -y 24 "env XDG_CONFIG_HOME=$CFG XDG_DATA_HOME=$CFG/data XDG_CACHE_HOME=$CFG/cache sh"
sleep 0.5
keys() { $T send-keys "$@"; sleep 0.3; }
cap() { $T capture-pane -p; }
want() { # description, pattern
  if cap | grep -qE "$2"; then echo "ok    $1"; else echo "FAIL  $1 (no /$2/)"; cap; fails=$((fails+1)); fi
}
# Like want, but gives it up to so many seconds.
soon() { i=0; while [ $i -lt $(($3 * 4)) ] && ! cap | grep -qE "$2"; do sleep 0.25; i=$((i+1)); done; want "$1" "$2"; }
# Word by word, so the run is long enough to be kept.
slowly() { n=0; for w in $1; do n=$((n+1)); [ $n -gt 1 ] && w=" $w"; $T send-keys -l "$w"; sleep 0.15; done; sleep 0.3; }
start() { keys "clear; $1$BIN $2; echo exit=\$?" Enter; sleep 0.4; }

start "" "words 10 --seed 42"
want "start screen" "clackr +ember"
words=$(cap | sed -n '/10 *25 *50/,$p' | sed 1,2d | head -3 | tr '\n' ' ' | tr -s ' ')
words=$(echo $words | cut -d' ' -f1-10)
slowly "$words"
want "perfect run shows results" "accuracy +100.0%"
keys r
want "repeat keeps the words" "$(echo $words | cut -d' ' -f1-5)"
keys -l "zzz"
$T resize-window -x 60 -y 12; sleep 0.4
want "resize mid-test" "0/10"
keys BTab; keys Tab
want "tab starts over" "‹ words ›"
$T resize-window -x 100 -y 24; sleep 0.3
keys C-c
want "ctrl-c leaves cleanly" "exit=0"
keys -l "echo still-here"; keys Enter
want "shell echoes after exit" "^still-here"

start "" "time 1 --seed 1"
keys -l "a"; sleep 1.3
want "timer ends the test by itself" "words per minute"
keys Escape; sleep 0.3
want "esc leaves results" "exit=0"

start "TERM=xterm COLORTERM= " "words 10"
want "plain xterm" "clackr"
keys C-c
start "NO_COLOR=1 " "words 10"
want "NO_COLOR" "clackr"
keys C-c
start "" "time"
keys Right
keys C-c
grep -q "time = 60" "$CFG/clackr/config.toml" && echo "ok    settings saved" || { echo "FAIL  settings saved"; fails=$((fails+1)); }
start "" "--theme nosuch"
want "bad theme falls back" "no theme .nosuch."
keys C-c
start "CLACKR_PANIC=1 " "words 10"
want "panic restores the terminal" "exit=101"
keys -l "echo after-panic"; keys Enter
want "shell echoes after panic" "^after-panic"
H=$CFG/data/clackr/history.jsonl
file_has() { if grep -q "$2" "$3" 2>/dev/null; then echo "ok    $1"; else echo "FAIL  $1"; fails=$((fails+1)); fi; }
file_has "results are kept" '"kind":"words 10 english"' "$H"
start "" "words 10 --seed 42"
slowly "$words"
want "best is remembered between runs" "best [0-9]+|new best"
keys C-r
want "history lists results" "words 10 english"
keys Escape; keys Escape
start "" "words"
keys C-p; keys -l "difficulty"; keys Enter; keys -l "expert"; keys Enter
keys C-c
file_has "palette changes are saved" 'difficulty = "expert"' "$CFG/clackr/config.toml"
start "" "--theme moss"
keys C-s; keys Escape; keys C-c
if grep -q moss "$CFG/clackr/config.toml"; then echo "FAIL  options are not saved"; fails=$((fails+1)); else echo "ok    options are not saved"; fi
start "" "zen"
keys -l "hello there"; sleep 1; keys Escape
want "zen finishes with esc" "words per minute"
keys Escape
printf 'alpha \342\200\234beta\342\200\235 gamma\n' > "$CFG/t.txt"
start "" "custom $CFG/t.txt"
want "custom file, quotes made plain" 'alpha "beta" gamma'
keys C-c
start "cat $CFG/t.txt | " "custom -"
want "custom from a pipe" 'alpha "beta" gamma'
keys -l 'alpha "beta" gamma'
want "keys work after a pipe" "words per minute"
keys Escape
want "clean exit after a pipe" "exit=0"
start "" "custom"
want "custom without text explains itself" "paste some text"
keys -l x
$T set-buffer "pasted words here"; $T paste-buffer -p; sleep 0.3
want "paste supplies the text" "pasted words here"
keys C-c
start "" "custom /nope"
want "missing file is reported" "/nope: No such file"
start "" "quote"
want "quote mode" "any +short +medium"
keys C-c
start "" "time --set tape=letter --set timer=bar --set pace=custom"
keys -l "abc"; sleep 1.2
want "tape, bar and pace together" "━|─"
keys C-c
start "" "web --set offline=on"
want "web offline uses a book" "nothing from the web yet"
[ -e "$CFG/cache/clackr" ] && { echo "FAIL  offline leaves no cache"; fails=$((fails+1)); } || echo "ok    offline leaves no cache"
keys C-c
start "https_proxy=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 " "web"
sleep 1
want "no connection is reported and playable" "web: "
keys C-c
mkdir -p "$CFG/cache/clackr"
P="Cached words for a quiet afternoon by the river, long enough to be kept and easy enough to type without any trouble at all."
printf '{"text":"%s","credit":"Wikipedia, \\"River\\"\\nhttps://en.wikipedia.org/wiki/River\\nCC BY-SA 4.0, adapted"}\n' "$P" > "$CFG/cache/clackr/web.jsonl"
start "" "web --set offline=on"
want "cached text is used offline" "Cached words for a quiet"
want "credit is shown" "CC BY-SA 4.0"
keys -l "$P"
want "credit is on the results" "en.wikipedia.org/wiki/River"
keys Escape
start "" "code sql 2 --seed 3"
want "code mode" "rust +python .*sql"
want "enter marks" "↵"
keys Tab; want "tab gives new code" "↵"
keys C-c
mkdir -p "$CFG/clackr/code"
printf '=== mine\nif ok {\n    run(1)\n}\n' > "$CFG/clackr/code/mylang.txt"
start "" "code mylang"
keys -l "if ok {"; keys Enter; keys -l "run(1)"; keys Enter; keys -l "}"
want "own code pack, indent filled in" "accuracy +100.0%"
want "snippet is named" "mylang: mine"
keys Escape
start "" "code mylang --set auto_indent=off"
keys -l "if ok {"; keys Enter; keys Tab; keys -l "run(1)"; keys Enter; keys -l "}"
want "tab types the indent" "accuracy +100.0%"
keys Escape
start "" "code cobol"
want "unknown language lists the known ones" "try rust, python"
start "" "web biology short --set offline=on"
want "topic and length from the command line" "biology.*short"
keys Right; keys C-c
start "" "cadence normal paper_boats --set sound=off"
want "cadence waits for a key" "press a key to start"
want "cadence shows the verse" "dark brown is the river"
keys x; soon "cadence counts in" "0/69.*●" 3
soon "the marker sweeps" "▼" 6
soon "a word passed by is missed" "missed" 6
keys Tab; want "tab starts the track over" "press a key to start"
keys C-c
mkdir -p "$CFG/clackr/songs"
printf '[ti:Own Song]\n[00:02.00]one two\n[00:04.00]three\n' > "$CFG/clackr/songs/own.lrc"
start "" "cadence hard own"
want "cadence with own lyrics" "Own Song"
keys x; soon "own lyrics run to the end" "rank +D" 12
keys q

mkdir -p "$CFG/clackr/breach"
cat > "$CFG/clackr/breach/drill.toml" <<'TOML'
title = "Drill"
brief = "Two commands at {org}."
done = "Drill over."
[prompts]
local = "{op}@{box}:~$ "
[[step]]
stage = "recon"
at = "local"
goal = "Say hello"
cmd = ["echo hello"]
out = "hello back"
[[step]]
stage = "clean up"
at = "local"
goal = "Leave a file, if this were real"
cmd = ["touch clackr-breach-ran"]
TOML
start "" "breach easy drill --seed 7"
want "own mission" "Drill +Say hello"
keys -l "echo hellp"; keys Enter
want "a wrong command is not accepted" "0/2"
keys BSpace; keys -l "o"; keys Enter
want "output is shown" "hello back"
want "trace meter" "trace .* [0-9]+%"
keys -l "touch clackr-breach-ran"; keys Enter
want "mission is ranked" "rank +[SABCD]"
want "mission ends" "Drill over"
keys Escape
if [ -e clackr-breach-ran ] || [ -e "$HOME/clackr-breach-ran" ]; then echo "FAIL  nothing is run"; fails=$((fails+1)); else echo "ok    nothing is run"; fi
start "" "breach hard night_ferry --seed 3"
want "bundled mission" "Night Ferry"
keys C-c
start "" "breach easy nosuch"
want "unknown mission lists the known ones" "try random, paper_lantern"
printf 'Fără îndoială, știința și țara\n' > "$CFG/ro.txt"
start "" "custom $CFG/ro.txt"
want "Romanian without diacritics" "Fara indoiala, stiinta si tara"
keys C-c
mkdir -p "$CFG/clackr/words"
printf 'când\nîn\nșapte\nță\n' > "$CFG/clackr/words/romana.txt"
start "" "words 25 --set language=romana"
want "Romanian word list without diacritics" "(cand|in|sapte|ta) (cand|in|sapte|ta)"
if cap | grep -q "[ăâîșț]"; then echo "FAIL  no diacritics left"; fails=$((fails+1)); else echo "ok    no diacritics left"; fi
keys C-c
if [ "${LIVE:-}" = 1 ]; then
  rm -rf "$CFG/cache"
  start "" "web"
  soon "live: a real article arrives by itself" "https://en.wikipedia.org/wiki/" 30
  keys C-c
  n=$(wc -l < "$CFG/cache/clackr/web.jsonl")
  start "" "web tech"
  soon "live: a topic" "https://en.wikipedia.org/wiki/" 40
  cap | grep "Wikipedia,"
  keys C-c
  [ "$n" -gt 5 ] && echo "ok    live: $n passages cached" || { echo "FAIL  live: cache"; fails=$((fails+1)); }
fi
[ $fails -eq 0 ] && echo "all passed" || { echo "$fails failed"; exit 1; }

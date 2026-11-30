# Roadmap

## Next

Play it, fix what feels wrong, make the repository public, first release.

## Race: two or more players, joined by a lobby code

Not started. How to keep it as fast as the rest:

- **Nothing about typing waits for the network.** Every player runs the same local engine as
  today. The network only moves opponents' markers, on its own thread.
- **The text is agreed, not streamed.** The host picks mode and text; players get it before the
  countdown. Generated tests need only a seed, settings and a content version.
- **Small updates.** Each player sends characters done, mistakes and time since the start, about
  8 times a second and only when changed (under 20 bytes). Opponents are drawn with the pace
  caret code, moved smoothly between updates.
- **Fair start.** Clients measure their clock offset with a few pings and start on a shared
  timestamp, so lag does not cost anyone time. Finish times come from each player's own clock.
- **Lobby code**: short and easy to say (such as `K7QM-4T`), random, short-lived, with limits on
  wrong guesses. Names are chosen per lobby; no accounts.
- **Two ways to connect**: on the same network, the host listens directly and no server is
  needed. Over the internet, a small relay only forwards messages and forgets lobbies when they
  end. The relay is a separate program that anyone can run.
- **Cheating**: a client can always lie, so the relay checks only what it can (possible speeds,
  updates that go forward, times that match). Friends first; no global ranking.
- **Leaving and returning**: a dropped player's marker freezes; they can rejoin with the same
  code until the race ends.
- **Cost when unused**: none. It sits behind its own build feature, like web mode, and respects
  `offline`.

Smallest useful version: LAN race for 2 to 8 players with a lobby code, countdown, live markers
and a result table. Then the relay. Then rematches, spectators, code and Breach races.

To decide when it starts: who runs the relay, and whether races count in history.

## Rhythm: typing on the beat (working name: Cadence)

An idea, not started. Type lyrics or verse in time with music.

**What was filtered out, and why**

- *Every letter on its own beat.* Sung lines need 5 to 15 letters a second; nobody can aim each.
  The **word** is the note: its first letter is timed, the rest only has to be right and done
  before the next word.
- *Notes flying at you.* Text that moves is hard to read and a terminal moves in whole cells. The
  line stays still; a beat marker sweeps along it and words light up when they are due.
- *Popular songs and their lyrics in the app.* Both are copyrighted, and so are most lyric sites.
  Nothing like that is bundled or downloaded. You bring your own files; what comes with the app
  is original or public domain.
- *Starting an outside music player.* clackr never runs other programs.
- *Looking like an existing rhythm game.* No borrowed names, circles, sounds or scoring.

**What is left**

- Each word is judged by its first letter: *tight* (within 45 ms), *close* (100 ms) or *late*. A
  word with a mistake, or not finished in time, breaks the streak. Score is timing x accuracy.
- Levels thin the text: easy asks for the strong beats, normal for most words, hard for all. The
  speed each line needs is worked out first, so a song says "needs 70 wpm" before it starts.
- A one-off calibration (tap along to eight beats) measures sound and keyboard delay.
- Results add a timing picture: early and late, word by word, and whether you rush or drag.

**In this order, each worth having by itself**

1. *Metronome.* Any text at a chosen tempo, with a visual beat and no sound. Trains even typing,
   needs no new dependency, and proves the timing.
2. *Built-in tracks.* Short original loops made by a tiny synthesizer, as a few hundred bytes of
   notes each, under public-domain poems. Sound sits behind its own build feature, so the plain
   binary stays small.
3. *Your songs.* Your own audio file with a timed `.lrc` file next to it. Read from disk only.
   Romanian lyrics lose their diacritics like all other text.
4. *Duels* on the same track, once races exist.

To decide when it starts: whether step 2 may add about 1 MB to the binary, and which tempo and
style the first tracks have.

## Later

Daily challenge, ghost racing against your own runs, weak-key practice, git/vim/regex drills,
endless Breach, key sounds, more languages.

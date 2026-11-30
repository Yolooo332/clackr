# Roadmap

## Next

Play it, fix what feels wrong, first release.

## Race: two or more players

Not started, and next after Cadence. What was measured and decided:

- **No server to begin with.** On one network the host is found by a broadcast; elsewhere you give an
  address (Tailscale and the like work as they are). Only joining by code alone across two homes needs
  a small helper that introduces the players, and that comes later.
- **Nothing about typing waits for the network.** Every player runs the same local engine as today. The
  network only moves opponents' carets, on its own thread.
- **A small protocol of our own over UDP**, encrypted with the library already used for HTTPS: about
  0.1 MB more. A peer-to-peer library was tried and adds 7 MB and 318 crates.
- **Every key is sent as it is typed**, with its time, and repeated in later packets, so a lost one does
  not matter. Opponents are played back about 100 ms behind, which hides the network's unevenness (over
  Wi-Fi half the packets took 9 ms, one in a hundred over 100).
- **Opponents see how far you are, never what you typed.**
- **The host is the hub** and fixes the text and the rules. Generated text needs only a seed, settings and a
  content version.
- **Fair start.** Clocks are compared with a few pings and everyone starts on a shared moment; finish times
  come from each player's own clock.
- **Lobby code**: short, random, short-lived, with limits on wrong guesses. No accounts.
- **Cheating**: a client can always lie, so only the impossible is refused. Friends first, no global ranking.
- **Leaving and returning**: a dropped player's caret freezes and can come back until the race ends.
- **Races are in your history but not in your personal bests.**
- **Cost when unused**: none. Its own build feature, and `offline` is respected.

Smallest useful version: 2 to 8 players, countdown, live carets and a result table. Then rematches,
spectators, code and Breach races, duels in Cadence, and the helper.

## Cadence

Built. Left for later: a calibration you tap along to (the results suggest an offset already), more tracks,
and duels once races exist.

## Later

Daily challenge, ghost racing against your own runs, weak-key practice, git/vim/regex drills,
endless Breach, key sounds, more languages.

# Contributing

Bug reports, missions, tracks, themes, word lists and code are all welcome.

**Something is wrong?** Open an issue with your terminal, your system and what `clackr --version` prints.
If it feels slow, add what `clackr --bench-latency` prints.

**An idea for something big?** Open an issue first, so nobody builds it twice.

## Code

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release && tools/e2e.sh    # needs tmux
```

A new mode is one file in `src/modes` and one line in its `REGISTRY`.

A few things the project keeps to:

- A key reaches a finished frame in under a millisecond. `clackr --bench-latency` checks it.
- Handling a key allocates no memory; a test checks that.
- Nothing is drawn while nothing changes.
- clackr never runs a command. What you type is only text.
- Only web mode opens a connection.

## Text, music and missions

Everything bundled has to be your own work or in the public domain, with its source in
[`data/SOURCES.md`](data/SOURCES.md). Please don't send lyrics, recordings, word lists or quotes copied from
other sites or games: credit alone doesn't make them free to share.

Romanian text is written without diacritics. Addresses in missions come from private or documentation ranges,
and hosts are under `.test`.

By sending a change you agree that it is released under the [MIT license](LICENSE).

# Releasing

Once, before the first release:

1. Create the repository and set `repository = "https://..."` in `Cargo.toml`. Wikimedia asks
   programs to send a contact address; clackr sends this one.
2. Check that the name is still free on crates.io and Homebrew.
3. Create a tap repository (`homebrew-tap`) if you want `brew install`.

Every release:

1. Set the version in `Cargo.toml`, run `cargo check`, and add a section to `CHANGELOG.md`.
2. Run `cargo test`, `tools/e2e.sh`, `LIVE=1 tools/e2e.sh` and `--bench-latency` on macOS and Linux.
   Start the **release** workflow by hand: it builds all five targets without releasing anything.
   Play each mode once in a real terminal.
3. `python3 -I tools/record.py docs/demo.svg` if the look changed.
4. `cargo publish --dry-run`.
5. Tag `vX.Y.Z` and push the tag. The release workflow builds five targets and leaves a **draft**
   release with checksums and `clackr.rb`.
6. The first time: put this in the README, next to `git clone` (it downloads and checks the release):
   `curl -fsSL https://raw.githubusercontent.com/Yolooo332/clackr/main/install.sh | sh`
   and for Windows: `irm https://raw.githubusercontent.com/Yolooo332/clackr/main/install.ps1 | iex`
7. Look the draft over, publish it, copy `clackr.rb` to the tap, and run `cargo publish`.

`tools/package.sh TARGET` builds one archive locally.

The Windows build is not signed, so SmartScreen may ask once about a downloaded copy.
The macOS builds are not signed or notarized. Homebrew and `cargo install` are unaffected; an
archive downloaded with a browser has to be allowed once in System Settings.

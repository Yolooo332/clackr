# Releasing

Once, before the first release:

1. Check that the name is still free on crates.io and Homebrew.
2. Create a tap repository (`homebrew-tap`) if you want `brew install`.

Every release:

1. Set the version in `Cargo.toml`, run `cargo check`, and add a section to `CHANGELOG.md`.
2. Run `cargo test`, `tools/e2e.sh`, `LIVE=1 tools/e2e.sh` and `--bench-latency` on macOS and Linux.
   Play each mode once in a real terminal.
3. `python3 -I tools/record.py docs/demo.svg` if the look changed.
4. `cargo publish --dry-run`.
5. Start the **release** workflow by hand on `main` with "draft" on. It builds five targets, tries the
   installers and the formula on them, and leaves a **draft** release with checksums and `clackr.rb`.
   Start it again to replace the draft.
6. Look the draft over and publish it, which makes the tag. Then copy `clackr.rb` to the tap and run
   `cargo publish`.

`tools/package.sh TARGET` builds one archive locally.

The Windows build is not signed, so SmartScreen may ask once about a downloaded copy.
The macOS builds are not signed or notarized. Homebrew and `cargo install` are unaffected; an
archive downloaded with a browser has to be allowed once in System Settings.

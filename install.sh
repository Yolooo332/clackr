#!/bin/sh
# Install clackr so that typing `clackr` just works.
#
#   ./install.sh            from a checkout: builds it (needs Rust)
#   sh install.sh           elsewhere: downloads the latest release
#
# CLACKR_BIN=DIR picks the folder. Nothing but that one file is written.
set -eu

repo=https://github.com/Yolooo332/clackr
say() { printf '%s\n' "$*"; }
die() { printf 'clackr: %s\n' "$*" >&2; exit 1; }
on_path() { case ":$PATH:" in *":$1:"*) return 0 ;; esac; return 1; }

# A folder that is already on PATH means no setup afterwards.
choose() {
  if [ -n "${CLACKR_BIN:-}" ]; then say "$CLACKR_BIN"; return; fi
  for d in "$HOME/.local/bin" "$HOME/bin" "$HOME/.cargo/bin" /usr/local/bin; do
    if on_path "$d" && { [ -w "$d" ] || { [ ! -e "$d" ] && case $d in "$HOME"/*) true ;; *) false ;; esac; }; }; then
      say "$d"; return
    fi
  done
  say "$HOME/.local/bin"
}

main() {
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  trap 'exit 1' INT TERM
  here=
  case $0 in *install.sh) here=$(cd "$(dirname "$0")" && pwd) ;; esac
  if [ -n "$here" ] && grep -qs '^name = "clackr"' "$here/Cargo.toml"; then
    command -v cargo >/dev/null || die "building needs Rust: https://rustup.rs"
    say "building (about a minute)..."
    (cd "$here" && cargo build --quiet --locked --release --target-dir "${CARGO_TARGET_DIR:-$here/target}")
    cp "${CARGO_TARGET_DIR:-$here/target}/release/clackr" "$tmp/clackr"
  else
    download
  fi
  "$tmp/clackr" --version >/dev/null || die "that build does not run on this machine"

  bin=$(choose)
  mkdir -p "$bin"
  # Moved into place, so a running clackr is not disturbed.
  cp "$tmp/clackr" "$bin/.clackr.new" && chmod 755 "$bin/.clackr.new" && mv -f "$bin/.clackr.new" "$bin/clackr"
  say "installed $("$bin/clackr" --version) in $bin"

  if ! on_path "$bin"; then
    case ${SHELL:-} in
      */zsh) rc=~/.zshrc ;;
      */bash) rc=~/.bashrc ;;
      *) rc= ;;
    esac
    say ""
    say "That folder is not on your PATH yet. Run this once, then open a new terminal:"
    case ${SHELL:-} in
      */fish) say "  fish_add_path $bin" ;;
      *) say "  echo 'export PATH=\"$bin:\$PATH\"' >> ${rc:-~/.profile}" ;;
    esac
  else
    first=$(command -v clackr || true)
    if [ -n "$first" ] && [ "$first" != "$bin/clackr" ]; then
      say "note: another clackr comes first on your PATH: $first"
    fi
    say "type:  clackr"
  fi
}

download() {
  command -v curl >/dev/null || die "downloading needs curl"
  case $(uname -s) in
    Darwin) os=apple-darwin ;;
    Linux) os=unknown-linux-musl ;;
    *) die "only macOS and Linux are supported" ;;
  esac
  case $(uname -m) in
    arm64 | aarch64) arch=aarch64 ;;
    x86_64 | amd64) arch=x86_64 ;;
    *) die "no build for $(uname -m)" ;;
  esac
  base=$repo/releases/latest/download
  curl -fsSL --proto '=https' -o "$tmp/SHA256SUMS" "$base/SHA256SUMS" || die "no release to download yet"
  file=$(awk '{print $2}' "$tmp/SHA256SUMS" | grep -- "-$arch-$os.tar.gz\$") || die "no build for $arch-$os"
  say "downloading $file..."
  curl -fsSL --proto '=https' -o "$tmp/$file" "$base/$file"
  if command -v sha256sum >/dev/null; then sum=$(sha256sum "$tmp/$file"); else sum=$(shasum -a 256 "$tmp/$file"); fi
  grep -q "^${sum%% *}  *\**$file\$" "$tmp/SHA256SUMS" || die "the download is damaged"
  tar -xzf "$tmp/$file" -C "$tmp"
  mv "$tmp/${file%.tar.gz}/clackr" "$tmp/clackr"
}

# Last, so a download that is cut short does nothing.
main

#!/bin/sh
# Write a Homebrew formula to stdout.
# Usage: tools/formula.sh VERSION REPO_URL SHA256SUMS
set -eu
version=$1 repo=$2 sums=$3
sha() {
  s=$(awk -v f="clackr-$version-$1.tar.gz" '$2 == f || $2 == "*" f { print $1 }' "$sums")
  [ ${#s} -eq 64 ] || { echo "no checksum for $1" >&2; exit 1; }
  echo "$s"
}
part() { # target, indent is fixed
  sum=$(sha "$1")
  cat <<EOF
      url "$repo/releases/download/v$version/clackr-$version-$1.tar.gz"
      sha256 "$sum"
EOF
}
a=$(part aarch64-apple-darwin) b=$(part x86_64-apple-darwin)
c=$(part aarch64-unknown-linux-musl) d=$(part x86_64-unknown-linux-musl)
cat <<EOF
class Clackr < Formula
  desc "Very fast typing trainer for the terminal"
  homepage "$repo"
  version "$version"
  license "MIT"

  on_macos do
    on_arm do
$a
    end
    on_intel do
$b
    end
  end

  on_linux do
    on_arm do
$c
    end
    on_intel do
$d
    end
  end

  def install
    bin.install "clackr"
    man1.install "man/clackr.1"
    bash_completion.install "completions/clackr.bash" => "clackr"
    zsh_completion.install "completions/_clackr"
    fish_completion.install "completions/clackr.fish"
    doc.install "THIRD_PARTY.md", "DATA_SOURCES.md"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/clackr --version")
    assert_match "breach", shell_output("#{bin}/clackr --help")
  end
end
EOF

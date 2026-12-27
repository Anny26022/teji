#!/bin/sh
# Installs teji on macOS or Linux from its GitHub releases.
# TEJI_VERSION picks a version and TEJI_INSTALL_DIR a folder.
set -eu

releases=${TEJI_RELEASES:-https://github.com/Anny26022/teji/releases}

fail() {
    printf 'teji install: %s\n' "$*" >&2
    exit 1
}
get() { curl --proto-redir '=https' -fsSL "$@"; }

case "$(uname -s)" in
    Linux) os=unknown-linux-musl ;;
    Darwin) os=apple-darwin ;;
    *) fail "this script is for macOS and Linux. On Windows use install.ps1." ;;
esac
case "$(uname -m)" in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) fail "there is no download for $(uname -m)." ;;
esac
if command -v sha256sum >/dev/null; then sha256=sha256sum; else sha256="shasum -a 256"; fi

version=${TEJI_VERSION:-}
if [ -z "$version" ]; then
    # GitHub sends /releases/latest on to /releases/tag/<tag>.
    latest=$(get -I -o /dev/null -w '%{url_effective}' "$releases/latest") || fail "could not find the latest release."
    version=${latest##*/}
fi
version=${version#v}
case "$version" in [0-9]*) ;; *) fail "there is no release yet." ;; esac

tmp=$(mktemp -d)
staged=
trap 'rm -rf "$tmp" ${staged:+"$staged"}' EXIT
trap 'exit 1' HUP INT TERM

file=teji-$version-$arch-$os.tar.gz
get "$releases/download/v$version/$file" -o "$tmp/$file" || fail "could not download $file."
get "$releases/download/v$version/checksums.txt" -o "$tmp/checksums.txt" || fail "could not download checksums.txt."
expected=$(awk -v file="$file" '$2 == file || $2 == "*" file {print $1}' "$tmp/checksums.txt")
actual=$($sha256 "$tmp/$file" | awk '{print $1}')
[ -n "$expected" ] && [ "$expected" = "$actual" ] || fail "$file does not match its checksum. Nothing was installed."

dir=${TEJI_INSTALL_DIR:-$HOME/.local/bin}
[ ! -d "$dir/teji" ] || fail "$dir/teji is a folder. Move it away, or set TEJI_INSTALL_DIR to another folder."
mkdir -p "$dir"
tar -xzf "$tmp/$file" -C "$tmp"
# Copy next to the old one, then swap, so a running teji is never half written.
# mktemp makes a file of its own, so nothing already there is written to.
staged=$(mktemp "$dir/.teji-new.XXXXXX")
cp "$tmp/teji" "$staged"
chmod 755 "$staged"
mv -f "$staged" "$dir/teji"

echo "Installed teji $version to $dir/teji"
case ":$PATH:" in
    *":$dir:"*) ;;
    *) echo "Add $dir to your PATH to run it as teji." ;;
esac

#!/usr/bin/env bash
# From TerraTerm's root, in Git Bash. Supply the trusted host archive and its SHA256.
set -euo pipefail
if [[ $# != 2 || ${1##*/} != reconsole-tty-windows-x64.zip || ! $2 =~ ^[[:xdigit:]]{64}$ ]]; then
    echo 'Usage: bash tools/package.sh PATH/reconsole-tty-windows-x64.zip SHA256' >&2
    exit 2
fi
mkdir -p target/dist
stage=$(mktemp -d target/portable.XXXXXX)
trap 'rm -rf "$stage"' EXIT
cp -- "$1" "$stage/host.zip"
printf '%s  %s\n' "$2" "$stage/host.zip" | sha256sum --check
tar="${SYSTEMROOT:-$SystemRoot}/System32/tar.exe"
for file in OpenConsole.exe LICENSE-Microsoft-Terminal; do
    "$tar" -xOf "$stage/host.zip" "$file" > "$stage/$file"
    test -s "$stage/$file"
done
check_x64() {
    local pe
    pe=$(od -An -tu4 -j60 -N4 "$1")
    [[ $(od -An -tx2 -j"$((pe+4))" -N2 "$1" | tr -d ' ') == 8664 ]] || { echo "Expected x64: $1" >&2; exit 1; }
}
check_x64 "$stage/OpenConsole.exe"
cargo build --release --locked --bins --target-dir target
for exe in terraterm.exe terraterm-serial.exe; do
    check_x64 "target/release/$exe"
    cp "target/release/$exe" "$stage/"
done
cp LICENSE LICENSE-Apache-2.0 LICENSE-TTerm NOTICE assets/fonts/OFL.txt "$stage/"
zip=terraterm-windows-x64.zip
"$tar" -a -cf "$stage/$zip" -C "$stage" terraterm.exe terraterm-serial.exe OpenConsole.exe LICENSE-Microsoft-Terminal LICENSE LICENSE-Apache-2.0 LICENSE-TTerm NOTICE OFL.txt
mv "$stage/$zip" target/dist/
(cd target/dist && sha256sum "$zip" | tee "$zip.sha256")

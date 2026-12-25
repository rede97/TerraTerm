#!/usr/bin/env bash
# From TerraTerm's root, in Git Bash. Supply the trusted host archive and its SHA256.
set -euo pipefail
if [[ ($# != 2 && ($# != 3 || $3 != --installer)) || ${1##*/} != reconsole-tty-windows-x64.zip || ! $2 =~ ^[[:xdigit:]]{64}$ ]]; then
    echo 'Usage: bash tools/package.sh PATH/reconsole-tty-windows-x64.zip SHA256 [--installer]' >&2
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
if [[ ${3:-} == --installer ]]; then
    version=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml)
    [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
    # Keep the pinned compiler private to this build. No system installation or PATH changes.
    curl.exe --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
        'https://github.com/jrsoftware/issrc/releases/download/is-6_7_3/innosetup-6.7.3.exe' -o "$stage/innosetup-6.7.3.exe"
    echo "9c73c3bae7ed48d44112a0f48e66742c00090bdb5bef71d9d3c056c66e97b732  $stage/innosetup-6.7.3.exe" | sha256sum --check
    MSYS2_ARG_CONV_EXCL='*' "$stage/innosetup-6.7.3.exe" /PORTABLE=1 /CURRENTUSER /VERYSILENT /SUPPRESSMSGBOXES \
        /NORESTART /NOICONS "/DIR=$(cygpath -aw "$stage/inno")" "/LOG=$(cygpath -aw "$stage/compiler.log")" \
        || { tail -25 "$stage/compiler.log"; exit 1; }
    MSYS2_ARG_CONV_EXCL='*' "$stage/inno/ISCC.exe" /Q "/DVersion=$version" \
        "/DPayload=$(cygpath -aw "$stage")" "/O$(cygpath -aw "$stage")" tools/setup.iss
    package=terraterm-setup-x64.exe
else
    package=terraterm-windows-x64.zip
    "$tar" -a -cf "$stage/$package" -C "$stage" terraterm.exe terraterm-serial.exe OpenConsole.exe LICENSE-Microsoft-Terminal LICENSE LICENSE-Apache-2.0 LICENSE-TTerm NOTICE OFL.txt
fi
mv "$stage/$package" target/dist/
(cd target/dist && sha256sum "$package" | tee "$package.sha256")

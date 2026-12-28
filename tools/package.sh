#!/usr/bin/env bash
# From TerraTerm's root in Git Bash, with the trusted SDK checkout at ../console_test.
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
    local mz pe header
    mz=$(od -An -tx2 -N2 "$1")
    pe=$(od -An -tu4 -j60 -N4 "$1" | tr -d '[:space:]')
    [[ $pe =~ ^[0-9]+$ ]] || { echo "Missing PE offset: $1" >&2; exit 1; }
    header=$(od -An -tx2 -j"$pe" -N6 "$1")
    [[ ${mz//[[:space:]]/} == 5a4d && ${header//[[:space:]]/} == 455000008664 ]] || { echo "Expected x64 PE: $1" >&2; exit 1; }
}
check_x64 "$stage/OpenConsole.exe"
cargo build --release --locked --bins --target-dir target
# Never pick up a manager from PATH, an old release, or another SDK checkout.
sdk=$(cargo pkgid --locked -p reconsole | tr -d '\r')
(
    cd ../console_test
    if [[ $sdk == path+file://* ]]; then
        local_sdk=$(cargo pkgid --locked -p reconsole | tr -d '\r')
        [[ $sdk == "$local_sdk" ]] || { echo 'ReConsole SDK path mismatch' >&2; exit 1; }
    else
        head=$(git rev-parse HEAD)
        changes=$(git status --porcelain)
        [[ ${sdk%%#*} == "git+https://github.com/rede97/ReConsole.git?rev=$head" && -z $changes ]] || {
            echo 'Use a clean ../console_test checkout at the pinned ReConsole SDK revision' >&2
            exit 1
        }
    fi
    cargo build --release --locked -p reconsole-service -p reconsole-launcher --bins --target-dir target
)
cp target/release/terraterm.exe ../console_test/target/release/{reconsole,luncher}.exe "$stage/"
check_x64 "$stage/terraterm.exe"
check_x64 "$stage/reconsole.exe"
check_x64 "$stage/luncher.exe"
cp ../console_test/LICENSE-MIT "$stage/LICENSE-ReConsole"
cp LICENSE LICENSE-Apache-2.0 LICENSE-TTerm NOTICE assets/fonts/OFL.txt "$stage/"

portable=terraterm-windows-x64.zip
"$tar" -a -cf "$stage/$portable" -C "$stage" terraterm.exe reconsole.exe luncher.exe OpenConsole.exe \
    LICENSE-ReConsole LICENSE-Microsoft-Terminal LICENSE LICENSE-Apache-2.0 LICENSE-TTerm NOTICE OFL.txt
packages=("$portable")
if [[ ${3:-} == --installer ]]; then
    version=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml)
    [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-beta\.[1-9][0-9]{0,4})?$ ]] || {
        echo 'Expected X.Y.Z or X.Y.Z-beta.N' >&2
        exit 1
    }
    IFS=. read -r major minor patch beta <<< "${version/-beta./.}"
    (( major <= 65535 && minor <= 65535 && patch <= 65535 && ${beta:-0} <= 65535 ))
    # Reuse the download, never an unverified compiler or a system installation.
    pinned=9c73c3bae7ed48d44112a0f48e66742c00090bdb5bef71d9d3c056c66e97b732
    cache=target/innosetup-6.7.3.exe
    if [[ -f $cache ]]; then
        cp -- "$cache" "$stage/innosetup-6.7.3.exe"
    else
        curl.exe --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
            'https://github.com/jrsoftware/issrc/releases/download/is-6_7_3/innosetup-6.7.3.exe' -o "$stage/innosetup-6.7.3.exe"
    fi
    echo "$pinned  $stage/innosetup-6.7.3.exe" | sha256sum --check
    if [[ ! -f $cache ]]; then cp -- "$stage/innosetup-6.7.3.exe" "$cache"; fi
    MSYS2_ARG_CONV_EXCL='*' "$stage/innosetup-6.7.3.exe" /PORTABLE=1 /CURRENTUSER /VERYSILENT /SUPPRESSMSGBOXES \
        /NORESTART /NOICONS "/DIR=$(cygpath -aw "$stage/inno")" "/LOG=$(cygpath -aw "$stage/compiler.log")" \
        || { tail -25 "$stage/compiler.log"; exit 1; }
    MSYS2_ARG_CONV_EXCL='*' "$stage/inno/ISCC.exe" /Q "/DVersion=$version" \
        "/DPayload=$(cygpath -aw "$stage")" "/O$(cygpath -aw "$stage")" tools/setup.iss
    packages+=(terraterm-setup-x64.exe)
fi
for package in "${packages[@]}"; do
    mv "$stage/$package" target/dist/
    (cd target/dist && sha256sum "$package" | tee "$package.sha256")
done

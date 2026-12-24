#!/usr/bin/env bash
# Run in WSL with native Windows Cargo and Linux Podman. Outputs stay local.
set -euo pipefail
cd "$(dirname "$0")/.."
win_env() {
    (cd /mnt/c && cmd.exe /d /c "echo %$1%" | tr -d '\r')
}
windows_temp=$(wslpath -u "$(win_env LOCALAPPDATA)")/Temp
cargo=$(wslpath -u "$(win_env USERPROFILE)")/.cargo/bin/cargo.exe
target=${GRAPEVINE_WINDOWS_TARGET:-"$windows_temp/grapevine-build-cache"}
[[ -x "$cargo" ]] || { echo "Missing Windows Cargo at $cargo" >&2; exit 1; }
win=$(mktemp -d "$windows_temp/grapevine.XXXXXXXX")
linux=$(mktemp -d)
trap 'rm -rf -- "$win" "$linux"' EXIT
cp -r Cargo.toml Cargo.lock src vendor packaging "$linux/"
cp -r "$linux"/{Cargo.toml,Cargo.lock,src,vendor} .cargo tools "$win/"
(
    cd "$win"
    flags=(-j 8 --locked --offline --target-dir "$(wslpath -w "$target")")
    "$cargo" test "${flags[@]}"
    "$cargo" build "${flags[@]}"
    "$cargo" build --release "${flags[@]}"
)
bash "$linux/packaging/linux/podman-build.sh" "$linux" all
mkdir -p target/{debug,release} dist/old
for profile in debug release; do
    cp "$target/$profile"/grapevine.{exe,pdb} "target/$profile/"
done
for rpm in dist/grapevine-*.rpm; do
    if [[ -f "$rpm" && ! -f "$linux/$rpm" ]]; then
        mv "$rpm" dist/old/
    fi
done
cp "$linux"/dist/grapevine-*.rpm dist/
sha256sum target/{debug,release}/grapevine.exe dist/grapevine-*.rpm

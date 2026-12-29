#!/bin/bash
# Builds the Linux program and its RPM inside an Enterprise Linux container.
# Run by podman-build.sh with VARIANT=el9 or el10; /work is the app folder, results go to
# /work/dist.
#   el9  - WebKitGTK 4.0 from the base repositories (RHEL / Alma / Rocky / Oracle Linux 9)
#   el10 - WebKitGTK 4.1 (RHEL 10 family with EPEL enabled; also suits current Fedora)
set -euo pipefail
VARIANT="${VARIANT:?el9 or el10}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' /work/Cargo.toml | head -1)"

echo "== [$VARIANT] installing build tools"
dnf -y -q install dnf-plugins-core >/dev/null
dnf config-manager --set-enabled crb >/dev/null 2>&1 || true
if [ "$VARIANT" = el9 ]; then
  MANIFEST=/work/packaging/linux/el9/Cargo.toml
  dnf -y -q install gcc-c++ make protobuf-compiler protobuf-devel libX11-devel pkgconf-pkg-config rpm-build gtk3-devel webkit2gtk3-devel
else
  MANIFEST=/work/Cargo.toml
  dnf -y -q install epel-release >/dev/null
  dnf -y -q install gcc-c++ make protobuf-compiler protobuf-devel libX11-devel pkgconf-pkg-config rpm-build curl gtk3-devel webkit2gtk4.1-devel libsoup3-devel
fi

export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v cargo >/dev/null 2>&1; then
  echo "== installing Rust"
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null
fi

echo "== [$VARIANT] building grapevine $VERSION"
export CARGO_TARGET_DIR="/target/$VARIANT"
export PROTOC=/work/packaging/linux/protoc
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo test --locked --release --manifest-path "$MANIFEST"
cargo build --locked --release --manifest-path "$MANIFEST"
BIN="$CARGO_TARGET_DIR/release/grapevine"

rm -rf /rpm && mkdir -p /rpm/SOURCES
cp "$BIN" /rpm/SOURCES/grapevine
"$BIN" --write-icon /rpm/SOURCES/grapevine.png
cp /work/packaging/linux/grapevine.desktop /work/packaging/linux/grapevine.metainfo.xml /rpm/SOURCES/

echo "== [$VARIANT] packaging RPM"
rpmbuild -bb /work/packaging/linux/grapevine.spec \
  --define "_topdir /rpm" \
  --define "app_version ${VERSION/-/\~}" \
  --define "build_number $(tr -d '[:space:]' </work/src/build_number)" >/dev/null

mkdir -p /work/dist
cp /rpm/RPMS/x86_64/*.rpm /work/dist/
for f in /rpm/RPMS/x86_64/*.rpm; do
  echo "== built $(basename "$f") ($(du -h "$f" | cut -f1)); it needs:"
  rpm -qp --requires "$f" | grep -v -e '^rpmlib(' | sed 's/^/   /'
done

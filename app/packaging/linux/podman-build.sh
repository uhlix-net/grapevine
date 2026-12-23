#!/bin/bash
# Builds the RPMs in Enterprise Linux containers (AlmaLinux = Red Hat Enterprise Linux rebuild).
# Usage: podman-build.sh <path to the app folder> [el9|el10|all]
set -euo pipefail
APP="${1:?app folder}"
WHICH="${2:-all}"

build() {
  local variant="$1" image="$2"
  # Rust, the build output and the package work area stay in named volumes so rebuilds are
  # quick and nothing is compiled on the slow Windows-shared folder. (They keep the app's old
  # name, sms-desk, so the caches built before the rename are reused.)
  podman run --rm \
    -e VARIANT="$variant" \
    -v "$APP":/work \
    -v sms-desk-cargo:/root/.cargo \
    -v sms-desk-rustup:/root/.rustup \
    -v sms-desk-target:/target \
    "$image" bash /work/packaging/linux/build-rpm.sh 2>&1 | grep -v "shared mount"
  return "${PIPESTATUS[0]}"
}

case "$WHICH" in
  el9)  build el9 docker.io/library/almalinux:9 ;;
  el10) build el10 docker.io/library/almalinux:10 ;;
  all)  build el9 docker.io/library/almalinux:9 && build el10 docker.io/library/almalinux:10 ;;
  *)    echo "unknown variant $WHICH"; exit 2 ;;
esac

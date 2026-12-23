#!/bin/bash
# Installs a built RPM into a fresh Enterprise Linux container with dnf (so the package
# manager pulls in GTK and WebKitGTK by itself), then starts the app on a virtual screen and
# saves a picture of its window.
# Usage: test-install.sh <path to the app folder> el9|el10|fedora
set -euo pipefail
APP="${1:?app folder}"
VARIANT="${2:?el9 or el10}"
case "$VARIANT" in
  el9)  IMAGE=docker.io/library/almalinux:9;  EXTRA=""; RPM=el9 ;;
  el10) IMAGE=docker.io/library/almalinux:10; EXTRA="epel-release"; RPM=el10 ;;
  fedora) IMAGE=registry.fedoraproject.org/fedora:latest; EXTRA=""; RPM=el10 ;;
esac

podman run --rm -e VARIANT="$VARIANT" -e EXTRA="$EXTRA" -e RPM="$RPM" -v "$APP":/work "$IMAGE" bash -c '
  set -e
  [ -n "$EXTRA" ] && dnf -y -q install $EXTRA >/dev/null
  echo "== dnf install of the package"
  dnf -y -q install /work/dist/grapevine-*.$RPM.x86_64.rpm
  rpm -q grapevine
  rpm -ql grapevine
  echo "== starting it on a virtual screen"
  if ! dnf -y -q install xorg-x11-server-Xvfb dbus-daemon >/dev/null 2>&1; then
    echo "== no virtual screen (Xvfb) in this distribution; install check only"
    exit 0
  fi
  Xvfb :99 -screen 0 1280x900x24 >/dev/null 2>&1 &
  sleep 2
  mkdir -p /work/shots
  # Containers cannot run WebKit'"'"'s process sandbox; this switch is for this test only.
  export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1
  DISPLAY=:99 dbus-run-session -- grapevine --screenshot /work/shots/linux-$VARIANT.png 2>&1 | tail -5 || \
    DISPLAY=:99 grapevine --screenshot /work/shots/linux-$VARIANT.png 2>&1 | tail -5
  ls -l /work/shots/linux-$VARIANT.png
' 2>&1 | grep -v "shared mount"

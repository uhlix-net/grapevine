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
  set -eo pipefail
  [ -n "$EXTRA" ] && dnf -y -q install $EXTRA >/dev/null
  echo "== dnf install of the package"
  latest=$(ls -v /work/dist/grapevine-*.$RPM.x86_64.rpm | tail -1)
  dnf -y -q install "$latest" mesa-dri-drivers
  rpm -V grapevine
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
  export DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1
  for view in signal google apps display scaled solarized bigdisplay elsewhere archived about welcome; do
    case "$view" in
      signal) args=(--sample-chats --theme light) ;;
      google) args=(--sample-chats --sample-google --theme dark) ;;
      apps) args=(--sample-chats --show-options --theme light) ;;
      display) args=(--sample-chats --show-display --theme uhlix) ;;
      scaled) args=(--sample-chats --theme uhlix --ui-scale 125) ;;
      solarized) args=(--sample-chats --theme "solarized light") ;;
      bigdisplay) args=(--sample-chats --show-display --ui-scale 150) ;;
      elsewhere) args=(--sample-chats --theme light --sample-elsewhere) ;;
      archived) args=(--sample-chats --theme light --show-archived) ;;
      about) args=(--sample-chats --show-about --theme dark) ;;
      welcome) args=() ;;
    esac
    shot="/work/shots/linux-$VARIANT-$view.png"
    timeout 60 dbus-run-session -- grapevine "${args[@]}" --screenshot "$shot" 2>&1 | tail -5
    test -s "$shot"
  done
' 2>&1 | grep -v "shared mount"

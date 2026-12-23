#!/bin/sh
# Looks for a virtual X screen (for test runs) in an Enterprise Linux 10 container.
podman run --rm docker.io/library/almalinux:10 bash -c '
  dnf -q install -y dnf-plugins-core epel-release >/dev/null 2>&1
  dnf config-manager --set-enabled crb >/dev/null 2>&1
  dnf -q provides "*/bin/Xvfb" "*/bin/xvfb-run" "*/bin/Xwayland" "*/bin/weston" 2>&1 | grep -E "^[a-z].*:" | sort -u | head
' 2>&1 | grep -v "shared mount"

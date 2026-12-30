# Grapevine for Linux (Red Hat and Fedora family)

Grapevine was called SMS Desk before version 0.4.0. The `grapevine` package replaces the old
`sms-desk` package, and on first start the app moves its saved sign-in from
`~/.local/share/sms-desk` to `~/.local/share/grapevine`, so the phone stays paired.

Two RPMs are built into `dist/`, because Red Hat 9 and Red Hat 10 ship different versions
of the WebKitGTK web engine:

| Package | For | Web engine it uses |
|---|---|---|
| `grapevine-<version>-24.el9.x86_64.rpm` | RHEL 9, AlmaLinux 9, Rocky Linux 9, Oracle Linux 9 | WebKitGTK 4.0 (standard repositories) |
| `grapevine-<version>-24.el10.x86_64.rpm` | RHEL 10, AlmaLinux 10, Rocky Linux 10, current Fedora, and Fedora Atomic systems such as Bazzite, Bluefin, Aurora and Silverblue | WebKitGTK 4.1 (on the RHEL 10 family it comes from EPEL) |

Grapevine shares its inbox and chat interface with Windows. Use Ctrl+F to search chats,
filter by unread or service, and open Settings for Messaging Apps, themes, compact
spacing and About. Google pairing, new chats and the full page use WebKitGTK.
Native Google sends and replies use the page script. If Google rejects an action,
use the full Google page. Signal supports linking, replies, reactions and chat actions.

Use an X11 session or XWayland on Wayland with OpenGL support. For Signal,
unlock a Secret Service keyring such as GNOME Keyring or KWallet. The encrypted
Signal database lives in the Grapevine data directory. Its key stays in the desktop
keyring. Disabling Signal preserves the link. Start over removes local Signal data.

## Installing

Red Hat 9 family:

    sudo dnf install ./grapevine-0.5.1~rc14-38.el9.x86_64.rpm

Red Hat 10 family (turn on EPEL first, once):

    sudo dnf install epel-release        # RHEL itself: see https://docs.fedoraproject.org/en-US/epel/
    sudo dnf install ./grapevine-0.5.1~rc14-38.el10.x86_64.rpm

Fedora (Workstation, KDE and other regular editions):

    sudo dnf install ./grapevine-0.5.1~rc14-38.el10.x86_64.rpm

dnf installs GTK and WebKitGTK automatically, and removes an old `sms-desk` package in the same
step. Afterwards, Grapevine appears in the applications menu. Remove it with
`sudo dnf remove grapevine`.

### Bazzite and other Fedora Atomic systems

These systems keep the operating system read-only, so packages are added ("layered") with
rpm-ostree instead of dnf, and take effect after a restart:

    rpm-ostree install ./grapevine-0.5.1~rc14-38.el10.x86_64.rpm
    systemctl reboot

If the old SMS Desk package is layered, swap it in the same step instead:

    rpm-ostree uninstall sms-desk --install ./grapevine-0.5.1~rc14-38.el10.x86_64.rpm
    systemctl reboot

rpm-ostree fetches GTK and WebKitGTK from Fedora's repositories if the system image doesn't
already include them. To update to a newer Grapevine package later:
`rpm-ostree uninstall grapevine --install ./grapevine-<new version>-4.el10.x86_64.rpm`, then
restart. Remove it with `rpm-ostree uninstall grapevine` and a restart.

Grapevine uses WebKitGTK’s fallback renderer on VMware, NVIDIA and software displays.
This avoids a blank page on some NVIDIA drivers and a startup crash on VMware guests
with 3D disabled, even when a render device is present. An existing
`WEBKIT_DISABLE_DMABUF_RENDERER` setting takes precedence.

For a one-time launch on an older build that fails with `GLXBadWindow`, run

    WEBKIT_DISABLE_DMABUF_RENDERER=1 grapevine

Your sign-in is kept in `~/.local/share/grapevine`.

## Building the packages (from Windows with WSL + Podman)

    wsl -d Ubuntu -- bash packaging/linux/podman-build.sh "$(wslpath -a .)" all

Test-install a package in a fresh container (`el9`, `el10` or `fedora`):

    wsl -d Ubuntu -- bash packaging/linux/test-install.sh "$(wslpath -a .)" el9

The files the old name used are kept in `packaging/linux/old/` for reference.

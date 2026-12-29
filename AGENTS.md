# Grapevine builds

For every app update, build Windows debug and release with matching PDBs and both Linux RPMs from the same source for parity and regression testing. Public releases go on the GitHub releases page; only publish one when asked. Each release gets a banner, `docs/release-<version>.png` (1280x400), at the top of the README and the release notes. The Windows installer is `app/packaging/windows/setup.nsi`. Increment `app/src/build_number` (shown in About and used as the RPM release) and update the install examples so existing Linux installations can upgrade.

From WSL run `bash app/tools/build-pair.sh` with Windows Cargo (offline dependencies cached) and Linux Podman. Set `GRAPEVINE_WINDOWS_TARGET` to a WSL path on the Windows drive to reuse a Windows Cargo target cache. The script tests all three targets before copying builds into `app/target/{debug,release}/` and `app/dist/`.

Run `bash packaging/linux/test-install.sh "$PWD" el9` from `app/` and repeat with `el10` and `fedora`. Compare the Windows and Linux sample chats, both Settings tabs and light/dark title bars. Report any missing builds or untested live messaging.

## macOS

Apple silicon only. On a Mac with Rust, the Command Line Tools and protoc, run `bash app/tools/build-mac.sh`. It tests, builds and ad-hoc signs `app/dist/Grapevine.app`, then packages it as a `.dmg`, which is how the Mac app is distributed (ad-hoc signed: the download notes must say how to open it; notarizing needs a Developer ID). The build Mac is earth; see AIKB `personal/dev-environment/earth.md`.

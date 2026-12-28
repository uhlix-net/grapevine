# Grapevine builds

For every app update, build Windows debug and release with matching PDBs and both Linux RPMs from the same source for parity and regression testing. Keep artifacts local and private. Increment `app/src/build_number` (shown in About and used as the RPM release) and update the install examples so existing Linux installations can upgrade.

From WSL run `bash app/tools/build-pair.sh` with Windows Cargo (offline dependencies cached) and Linux Podman. Set `GRAPEVINE_WINDOWS_TARGET` to a WSL path on the Windows drive to reuse a Windows Cargo target cache. The script tests all three targets before copying builds into `app/target/{debug,release}/` and `app/dist/`.

Run `bash packaging/linux/test-install.sh "$PWD" el9` from `app/` and repeat with `el10` and `fedora`. Compare the Windows and Linux sample chats, both Settings tabs and light/dark title bars. Report any missing builds or untested live messaging.

## macOS

Apple silicon only. On a Mac with Rust, the Command Line Tools and protoc, run `bash app/tools/build-mac.sh`. It tests, builds and ad-hoc signs `app/dist/Grapevine.app`, then packages it as a `.dmg`, which is how the Mac app is distributed (private testing only; public downloads need a Developer ID and notarization). The build Mac is earth; see AIKB `personal/dev-environment/earth.md`.

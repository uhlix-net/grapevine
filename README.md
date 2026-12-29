<p align="center">
  <img src="docs/release-0.5.0.png" alt="Grapevine 0.5.0" width="100%">
</p>

# Grapevine

Google Messages and Signal in one desktop window, for Windows, Linux and macOS.

Downloads are on the [releases page](https://github.com/uhlix-net/grapevine/releases/latest).

| Platform | File | Notes |
|---|---|---|
| Windows 10 and 11 | `grapevine_<version>_setup.exe` | Needs the Microsoft Edge WebView2 runtime, which Windows 11 includes. |
| RHEL, AlmaLinux, Rocky 9 | `grapevine-<version>-<build>.el9.x86_64.rpm` | Not signed. |
| RHEL, AlmaLinux, Rocky 10 and Fedora | `grapevine-<version>-<build>.el10.x86_64.rpm` | Not signed. RHEL family needs EPEL. |
| macOS on Apple silicon | `Grapevine-<version>-<build>-arm64.dmg` | Not notarized: the first time, try to open it, then choose **Open Anyway** under System Settings > Privacy & Security. |

Google Messages is used through Google's own web page. Signal is connected as a linked device
using [presage](https://github.com/whisperfish/presage) and libsignal. Grapevine is not made or
endorsed by Google or Signal.

Linux details are in [app/packaging/linux/README.md](app/packaging/linux/README.md); build rules in
[AGENTS.md](AGENTS.md).

## Updates

Grapevine checks GitHub for a newer release when it starts, and from **Settings > Updates**. It installs one only when you ask, then restarts.

## License

AGPL-3.0-only (see [LICENSE](LICENSE)), because Grapevine links the Signal libraries.

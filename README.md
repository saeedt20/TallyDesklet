<p align="center">
  <img src="data/icons/tallydesklet.svg" alt="TallyDesklet icon" width="72" height="72">
</p>

<h1 align="center">TallyDesklet</h1>
<p align="center">A compact system monitor for your Linux desktop.</p>
<p align="center">
  <a href="https://github.com/saeedt20/TallyDesklet/releases/latest"><img src="https://img.shields.io/github/v/release/saeedt20/TallyDesklet" alt="Latest release"></a>
  <a href="https://github.com/saeedt20/TallyDesklet/actions/workflows/ci.yml"><img src="https://github.com/saeedt20/TallyDesklet/actions/workflows/ci.yml/badge.svg" alt="Build and tests"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-green" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/language-Rust-orange" alt="Rust">
  <img src="https://img.shields.io/badge/desktop-Xfce-blue" alt="Xfce desktop">
</p>
<p align="center">
  <a href="https://github.com/saeedt20/TallyDesklet/releases/latest">Download</a> ·
  <a href="README.fa.md">فارسی</a> ·
  <a href="docs/USAGE.md">User guide</a> ·
  <a href="https://github.com/saeedt20/TallyDesklet/issues">Report an issue</a>
</p>

TallyDesklet puts CPU, RAM, filesystem capacity, network speed and observed daily/weekly traffic on one desktop card. Built in **Rust with native GTK 3 and Cairo**, it keeps measurements and preferences on your computer.

The target desktop is **Linux Mint 22.3 Xfce on X11**. Positioning and stacking depend on the window manager.

## Install

For Linux Mint 22.3 and Ubuntu 24.04 on amd64, download the [Debian package](https://github.com/saeedt20/TallyDesklet/releases/download/v0.5.0/tallydesklet_0.5.0-1_amd64.deb) and [SHA256SUMS](https://github.com/saeedt20/TallyDesklet/releases/download/v0.5.0/SHA256SUMS) from the [v0.5.0 release](https://github.com/saeedt20/TallyDesklet/releases/tag/v0.5.0). In the download directory, verify and install the package.

```sh
sha256sum -c SHA256SUMS
install -m 644 tallydesklet_0.5.0-1_amd64.deb /tmp/tallydesklet_0.5.0-1_amd64.deb
sudo apt install /tmp/tallydesklet_0.5.0-1_amd64.deb
tallydesklet
```

You can also [build the package from source](#build-and-test).

**Upgrading:** quit the running app with `tallydesklet --quit` before installation, then start it again. From Mint Meter, use `mint-meter --quit`; the compatibility launcher and one-time migration preserve existing data. See [migration details](docs/USAGE.md#upgrade-from-mint-meter).

APT resolves the system dependencies. The readable `/tmp` copy avoids `_apt` access notices from private home directories. Installation adds a launcher. Login startup is opt-in. Run as your ordinary user.

## Preview

<table>
<tr><th>Dark</th><th>Light</th></tr>
<tr><td><img src="docs/examples/dark.png" alt="Dark native GTK card with example readings" width="320"></td><td><img src="docs/examples/light.png" alt="Light native GTK card with example readings" width="320"></td></tr>
</table>

*The native GTK widget rendered with fixed example data. [More themes and Persian previews](docs/examples/README.md).*

## Features

- **One compact card:** CPU/RAM/disk, separate upload/download rates and 60-second graphs. Normal layout is 340 × 430 logical pixels; Compact is 320 × 342.
- **Six themes:** Ember, Mint, Ocean, Lilac, Paper and Silver, plus opacity, scale, accent and reduced-motion controls.
- **English and Persian:** LTR/RTL layouts with independent numeral and decimal/binary-unit choices.
- **Configurable monitoring:** sampling interval, one network interface, filesystem path and Saturday/Sunday/Monday week start.
- **Optional Xfce panel meter:** live download and upload rates beside your other panel items. [Panel setup](docs/USAGE.md#xfce-panel-network-meter)
- **Desktop controls:** dragging, position lock/reset, optional always-on-top/all-workspaces and opt-in login startup.
- **Optional alerts:** sustained memory/disk warnings; disabled by default and available while the app runs.

Appearance/display changes preview before saving. **Apply** commits settings; closing can discard unsaved changes. Full settings and behavior are in the [user guide](docs/USAGE.md).

## Reading the metrics

RAM means **total − available**. Disk means occupied filesystem capacity, not disk I/O. Network speed comes from counters on one selected interface, without generating speed-test traffic.

Daily and weekly totals count received + sent bytes **while TallyDesklet runs**. They persist across normal restarts but exclude closed-app traffic and ambiguous sampling gaps. They are observed usage, not an ISP billing record. [Definitions, VPN selection and persistence](docs/USAGE.md#what-the-numbers-mean).

## Everyday commands

| Command | Action |
|---|---|
| `tallydesklet` | Start; a repeat launch opens Settings |
| `tallydesklet --settings` | Open Settings |
| `tallydesklet --reset-position` | Recover the card's position |
| `tallydesklet --quit` | Close the app |

The gear opens Settings; right-click offers desktop controls. Login startup requires the installed launcher and remains your choice. Personal settings and bounded usage history stay in local XDG directories; no account, telemetry, cloud service or background web server is used.

## Build and test

```sh
git clone https://github.com/saeedt20/TallyDesklet.git
cd TallyDesklet
sudo apt install build-essential pkg-config libgtk-3-dev libfontconfig-dev \
  librsvg2-common iproute2 dpkg-dev python3
./scripts/dev-run.sh
cargo test --locked
./scripts/build-deb.sh
(cd dist && sha256sum -c SHA256SUMS)
```

Use Rust and Cargo **1.85 or newer**. The build produces an architecture-specific package in `dist/`. The packaging and GUI test tools use Python. See the [release instructions](docs/RELEASING.md) and [validation record](docs/TESTING.md) for isolated Xfwm4 tests.

## Help and license

- [User guide and troubleshooting](docs/USAGE.md) · [Release notes](docs/RELEASE_NOTES.md)
- [Contributing instructions](AGENTS.md) · [Design](docs/DESIGN.md)

To remove: quit the app, then `sudo apt remove tallydesklet`. Settings/history are preserved; disable opt-in startup first. [Data and legacy cleanup](docs/USAGE.md#preferences-and-removal).

Original application code and documentation are **[MIT-licensed](LICENSE)**, copyright © 2026 saeedt20. TallyDesklet is independent of Linux Mint. Review live screenshots before sharing; they can expose machine details and activity.

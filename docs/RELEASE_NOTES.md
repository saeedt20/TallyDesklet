# TallyDesklet 0.5.0 — Persian layout and Xfce panel meter

- Persian uses تالی‌دسکلت in About, Settings and the desktop card. Native
  title-bar controls, menus and dialogs follow the selected layout direction.
- The opt-in Xfce panel meter shows live download and upload rates from the
  same interface and sampler as the card. Enable it in **Settings → Monitoring**
  and add **Generic Monitor** to your panel with the command
  `tallydesklet --panel-meter`. [Panel setup](https://github.com/saeedt20/TallyDesklet/blob/v0.5.0/docs/USAGE.md#xfce-panel-network-meter)
- The release build uses Rust’s size optimization to keep the download compact.

## Install or upgrade

On Linux Mint 22.3 or Ubuntu 24.04 on amd64, download the
[Debian package](https://github.com/saeedt20/TallyDesklet/releases/download/v0.5.0/tallydesklet_0.5.0-1_amd64.deb)
and [SHA256SUMS](https://github.com/saeedt20/TallyDesklet/releases/download/v0.5.0/SHA256SUMS)
to the same directory. If upgrading, quit the running app with
`tallydesklet --quit` before installing.

```sh
sha256sum -c SHA256SUMS
install -m 644 tallydesklet_0.5.0-1_amd64.deb /tmp/tallydesklet_0.5.0-1_amd64.deb
sudo apt install /tmp/tallydesklet_0.5.0-1_amd64.deb
tallydesklet
```

[English README](https://github.com/saeedt20/TallyDesklet/blob/v0.5.0/README.md) ·
[Persian README](https://github.com/saeedt20/TallyDesklet/blob/v0.5.0/README.fa.md) ·
[Preview gallery](https://github.com/saeedt20/TallyDesklet/blob/v0.5.0/docs/examples/README.md)

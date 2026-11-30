# TallyDesklet 0.4.1 — Smaller download

The Debian package now links to the full-resolution preview gallery on
GitHub, reducing the download to about half the size of v0.4.0. It includes
the bilingual documentation, Vazirmatn fonts and native GTK 3 widget.

## Install or upgrade

On Linux Mint 22.3 or Ubuntu 24.04 on amd64, download the
[Debian package](https://github.com/saeedt20/TallyDesklet/releases/download/v0.4.1/tallydesklet_0.4.1-1_amd64.deb)
and [SHA256SUMS](https://github.com/saeedt20/TallyDesklet/releases/download/v0.4.1/SHA256SUMS)
to the same directory. If upgrading, quit the running app with
`tallydesklet --quit` before installing.

```sh
sha256sum -c SHA256SUMS
install -m 644 tallydesklet_0.4.1-1_amd64.deb /tmp/tallydesklet_0.4.1-1_amd64.deb
sudo apt install /tmp/tallydesklet_0.4.1-1_amd64.deb
tallydesklet
```

[English README](https://github.com/saeedt20/TallyDesklet/blob/v0.4.1/README.md) ·
[Persian README](https://github.com/saeedt20/TallyDesklet/blob/v0.4.1/README.fa.md) ·
[Preview gallery](https://github.com/saeedt20/TallyDesklet/blob/v0.4.1/docs/examples/README.md)

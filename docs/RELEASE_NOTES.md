# TallyDesklet 0.4.0 — Rust release

TallyDesklet now runs as a native Rust application with GTK 3 and Cairo. It shows
CPU, memory, disk capacity, network throughput and observed traffic totals on
the Xfce desktop. The six themes, English and Persian layouts, and optional
memory and disk alerts are available in the new build.

Existing TallyDesklet settings and usage history carry over. The `mint-meter`
command and first-launch migration remain available for Mint Meter users.
The amd64 Debian package installs the compiled widget. APT resolves its GTK 3
runtime dependencies.

## Install or upgrade

Download [tallydesklet_0.4.0-1_amd64.deb](https://github.com/saeedt20/TallyDesklet/releases/download/v0.4.0/tallydesklet_0.4.0-1_amd64.deb) and
[SHA256SUMS](https://github.com/saeedt20/TallyDesklet/releases/download/v0.4.0/SHA256SUMS) to the same directory.
If upgrading, quit the running app with `tallydesklet --quit` or `mint-meter --quit` first.

```sh
sha256sum -c SHA256SUMS
install -m 644 tallydesklet_0.4.0-1_amd64.deb /tmp/tallydesklet_0.4.0-1_amd64.deb
sudo apt install /tmp/tallydesklet_0.4.0-1_amd64.deb
tallydesklet
```

See the [English README](https://github.com/saeedt20/TallyDesklet/blob/v0.4.0/README.md),
[Persian README](https://github.com/saeedt20/TallyDesklet/blob/v0.4.0/README.fa.md)
and [GTK previews](https://github.com/saeedt20/TallyDesklet/blob/v0.4.0/docs/examples/README.md).

## Verification

Twenty headless tests and isolated GTK/Xfwm4 checks covered live sampling,
settings and usage migration, locale switching, notifications and desktop
controls. See the [validation record](https://github.com/saeedt20/TallyDesklet/blob/v0.4.0/docs/TESTING.md)
for the test environments and physical-session checklist.

# Native interface previews

All PNGs here are captures of the actual TallyDesklet GTK/Cairo implementation
with **fixed synthetic example readings**, `example0` as an illustrative interface,
and temporary XDG directories. The Rust preview generator uses the normal renderer with a fixed data source.
The running application always collects real readings.

`dark.png` is Ember, `light.png` is Paper; Mint/Ocean/Lilac/Silver have named
captures. `themes.png` combines these six actual captures. `persian.png` shows
RTL with Vazirmatn, `compact.png` the compact layout, and settings captures show
English and Persian appearance/display/desktop pages.

Generate the images from the checkout on a private D-Bus/Xvfb session.

```sh
profile=$(mktemp -d)
XDG_CONFIG_HOME="$profile" XDG_STATE_HOME="$profile/state" \
  dbus-run-session -- xvfb-run -a -s "-screen 0 1600x1000x24" \
  cargo run --locked --features previews --example render-examples -- docs/examples
rm -rf "$profile"
```

The package explicitly whitelists reviewed preview filenames. Real desktop/live
verification captures and resource logs remain ignored private local artifacts.

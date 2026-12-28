# Gaz logo

`logo.png` is the logo, trimmed, on a transparent background. Everything else is generated from it.

To change the logo, run this from the repository root on any computer with [uv](https://docs.astral.sh/uv/) and Rust:

```sh
uv run --with pillow --with potracer --with fonttools --with brotli python3 assets/brand/gaz/build.py --from <new-logo.png>
cargo run -p ardia-theme --example phone_tinted_app_icons
```

- `build.py` writes the Mac, Windows, iPhone and Android app icons, the alternate icons, the in-app marks, the docs and dashboard icons, and `app-icon.png`, `mark.png` and `mark.svg` here for the README and videos. Its plate colors are in `PLATES`. Choice identifiers such as `midnight-flat` stay, so saved preferences still resolve.
- `phone_tinted_app_icons` writes the phones' themed icons with the same plate colors as the Mac's themed Dock icon (`crates/ardia-theme/src/winter_icon.rs`).
- `tile-mask.png` is the shape of the app icon tile.
- One-color versions (the New Tab favicon, Android's themed icon, `mark.svg`) are traced from the logo's outline.
- The logo inside `engine/` is still Ardia's: changing a file there stops the app from finding its prebuilt engine. Replace it with the first engine build of our own.

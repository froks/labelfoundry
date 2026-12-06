# Building Labelfoundry

Labelfoundry is a [Tauri 2](https://tauri.app) application: a Rust backend with a web
frontend (SvelteKit, TypeScript) shown in the system WebKitGTK webview. These instructions
are for Debian/Ubuntu. Other distributions need the equivalent packages.

## Requirements

| Tool | Version | Notes |
|---|---|---|
| Rust | stable, edition 2024 (1.85+) | install with [rustup](https://rustup.rs) |
| Node.js | 20+ | with npm |
| WebKitGTK 4.1 and friends | — | installed by the setup script |
| CUPS | 2.x | only for the CUPS driver; `lp`, `lpstat` and `lpoptions` must be on `PATH` |
| fontconfig | — | `fc-list` lists the fonts offered in the editor |

## One-time system setup

```sh
sudo scripts/setup-system.sh
```

The script:

1. installs the Tauri build dependencies:
   `libwebkit2gtk-4.1-dev libxdo-dev librsvg2-dev libayatana-appindicator3-dev build-essential`
2. adds the udev rule `/etc/udev/rules.d/70-labelfoundry-brother-ql.rules`, which gives the
   logged-in user access to Brother printers' `/dev/usb/lp*` devices (normally only the
   `lp` group can open them), and reloads udev.

Check the printer access with:

```sh
ls -l /dev/usb/lp*          # a "+" after the permissions means an ACL was added
getfacl /dev/usb/lp0        # should list your user
```

If you prefer not to use the rule, adding yourself to the `lp` group works too
(`sudo usermod -aG lp $USER`, then log out and back in).

## Development build

```sh
npm install
npm run tauri dev
```

This starts the Vite dev server on port 1420 and the app with hot reload for the frontend.
Changes to Rust code rebuild and restart the app automatically.

## Release build and packages

```sh
npm run tauri build
```

The optimised binary is `target/release/labelfoundry`. Packages are written to
`target/release/bundle/`:

| Format | Path |
|---|---|
| Debian package | `bundle/deb/Labelfoundry_<version>_amd64.deb` |
| RPM | `bundle/rpm/Labelfoundry-<version>-1.x86_64.rpm` |
| AppImage | `bundle/appimage/Labelfoundry_<version>_amd64.AppImage` |

To build only one format, for example the Debian package:

```sh
npm run tauri build -- --bundles deb
```

Install it with `sudo apt install ./target/release/bundle/deb/Labelfoundry_*.deb`. The
packages don't include the udev rule, so run the setup script (or add the rule by hand) on
machines that print over USB.

## Checks

```sh
npm run check                          # Svelte/TypeScript type check
cargo test --workspace                 # Rust unit tests
cargo clippy --workspace --all-targets # Rust lints
```

## Troubleshooting

| Symptom | Fix |
|---|---|
| `Permission denied opening /dev/usb/lp0` | Run the setup script, or add yourself to the `lp` group. |
| No Brother printer in the list | Check that it's switched on and not in Editor Lite mode, and that `lsusb` shows it as a printer. |
| CUPS queues missing | Check that `lpstat -e` lists them and that CUPS is listening on `localhost:631`. |
| `Permission ... not found` while building | Capabilities in `src-tauri/capabilities/` reference a plugin that isn't installed. |
| Blank window under Wayland with some GPUs | Try `WEBKIT_DISABLE_DMABUF_RENDERER=1 npm run tauri dev`. |

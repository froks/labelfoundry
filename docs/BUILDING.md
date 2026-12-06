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
   `libwebkit2gtk-4.1-dev libxdo-dev librsvg2-dev libayatana-appindicator3-dev build-essential`,
   plus `patchelf` and `file` for building the AppImage;
2. installs the udev rule `packaging/linux/70-labelfoundry-brother-ql.rules` to
   `/etc/udev/rules.d/`, which gives the logged-in user access to Brother printers'
   `/dev/usb/lp*` devices (normally only the `lp` group can open them), and reloads udev.

With `--deps-only` it only installs the packages. CI uses that.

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
`.deb` and `.rpm` install the udev rule to `/usr/lib/udev/rules.d/` and reload udev
(`packaging/linux/postinst.sh`). The AppImage can't, so add the rule by hand on machines
that use it to print over USB.

Official releases are built by GitHub Actions; see [RELEASING.md](RELEASING.md).

## Checks

```sh
npm run check                          # Svelte/TypeScript type check
cargo test --workspace                 # Rust unit tests
cargo clippy --workspace --all-targets # Rust lints
cargo fmt --all                        # Rust formatting (rustfmt.toml: 120 columns)
```

CI runs the same checks, with warnings treated as errors, on every push and pull request.

## Troubleshooting

| Symptom | Fix |
|---|---|
| `Permission denied opening /dev/usb/lp0` | Run the setup script, or add yourself to the `lp` group. |
| No Brother printer in the list | Check that it's switched on and not in Editor Lite mode, and that `lsusb` shows it as a printer. |
| CUPS queues missing | Check that `lpstat -e` lists them and that CUPS is listening on `localhost:631`. |
| `Permission ... not found` while building | Capabilities in `src-tauri/capabilities/` reference a plugin that isn't installed. |
| `Failed to resolve import ".../.svelte-kit/generated/..."` in the app window after updating dependencies | Stale generated files and cached modules. Stop `tauri dev`, then `rm -rf .svelte-kit node_modules/.vite ~/.local/share/dev.froks.labelfoundry/WebKitCache` (keeps your autosave) and start again. |
| Blank window under Wayland with some GPUs | Try `WEBKIT_DISABLE_DMABUF_RENDERER=1 npm run tauri dev`. |

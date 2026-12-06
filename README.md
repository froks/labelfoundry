# Labelfoundry

[![CI](https://github.com/froks/labelfoundry/actions/workflows/ci.yml/badge.svg)](https://github.com/froks/labelfoundry/actions/workflows/ci.yml)

Labelfoundry is a desktop label designer for Linux. You design a label on screen, exactly as
it will come out of the printer, and print it with the printer's own options, such as auto cut.

It came out of a simple need: Brother's P-touch Editor only runs on Windows, and the Linux
options were either command-line tools or general-purpose designers that know nothing
about label printers. Labelfoundry talks to the printer itself. It asks which label roll is
loaded, sizes the workspace to match, and reports errors such as an empty roll or an open
cover while it prints.

![Labelfoundry editing a 29 mm continuous label with a QR code and text; the label length follows the content](docs/screenshots/editor.png)

## What it does

**Detect the loaded labels.** Press *Detect* (it also runs at startup). The printer reports
the loaded roll, for example "29 mm continuous" or "62 × 29 mm die-cut", and the workspace
switches to that size, with the printable area marked.

**Design.** Add text in any installed font, QR codes, barcodes (Code 128, Code 39, EAN-13/8,
UPC, ITF-14, Codabar), images, rectangles, ellipses and lines. Move them with the mouse or
arrow keys, resize and rotate them with handles, and snap them to the label edges, the
centre and each other. Undo, redo, copy and paste work as expected.

**Auto length on continuous tape.** On endless tape, the label length follows its content.
As you type or add a QR code, the label grows along the tape, and new objects are placed
after the existing ones. You can also set a fixed length.

<p>
  <img src="docs/screenshots/properties.png" width="49%" alt="A 62 × 29 mm die-cut shelf label with a barcode; the selected heading's properties are shown on the right">
  <img src="docs/screenshots/preview.png" width="49%" alt="Print preview showing the exact black-and-white dots that will be printed">
</p>

**Print what you see.** The preview shows the exact black-and-white dots that will be
printed, at the printer's resolution. Images are converted for the kind of picture: photos are
dithered, logos thresholded, and screenshots keep their text and thin lines. Labelfoundry
picks the mode and threshold automatically, and you can change both. Each printer shows its
own print options in the print bar: copies, auto cut, *cut every N labels*, *cut at end*,
speed or quality, and so on.

**Keep your work.** Labels are saved as `.lfy` files (plain JSON). The current design is
also saved automatically, so it's still there after a restart. A label designed for one
printer opens on the matching size on another.

## Supported printers

| Printer | How | Detect loaded labels |
|---|---|---|
| **Brother QL-600** | USB, directly (no driver needed) | yes |
| Other Brother QL with a 720-dot head (QL-700, QL-710W, QL-720NW) | USB, same protocol | yes; untested |
| **Any printer with a CUPS queue** (other label printers, office printers, ...) | through CUPS, using the queue's own driver | if the printer reports its loaded media over IPP |

Printing directly over USB is the most capable option: Labelfoundry waits for each label
and reports errors such as no media, cover open or cutter jam. The CUPS route works with
nearly any printer, but the label size has to be picked by hand unless the printer can
report it.

Support for more printer families can be added as drivers, see
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#adding-a-printer-driver).

## Installing

Download the `.deb`, `.rpm` or AppImage from the
[latest release](https://github.com/froks/labelfoundry/releases/latest):

```sh
sudo apt install ./labelfoundry_*_amd64.deb      # Debian, Ubuntu
sudo dnf install ./labelfoundry-*.x86_64.rpm     # Fedora, openSUSE: zypper install
```

The `.deb` and `.rpm` also install a udev rule that lets you print to Brother printers over
USB without root. With the AppImage, add the rule yourself:

```sh
sudo curl -o /etc/udev/rules.d/70-labelfoundry-brother-ql.rules \
  https://raw.githubusercontent.com/froks/labelfoundry/main/packaging/linux/70-labelfoundry-brother-ql.rules
sudo udevadm control --reload-rules && sudo udevadm trigger --subsystem-match=usbmisc
```

## Building from source

```sh
sudo scripts/setup-system.sh   # once: build dependencies + printer access rule
npm install
npm run tauri dev
```

Full instructions, including release builds and packages, are in
[docs/BUILDING.md](docs/BUILDING.md).

> **Brother QL printers:** if the *Editor Lite* LED is on, the printer shows up as a USB
> drive instead of a printer. Hold the Editor Lite button until the LED turns off.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>N</kbd> / <kbd>O</kbd> / <kbd>S</kbd> | New, open, save (<kbd>Shift</kbd>: save as) |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> | Print |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> | Undo / redo |
| <kbd>Ctrl</kbd>+<kbd>X</kbd> / <kbd>C</kbd> / <kbd>V</kbd> / <kbd>D</kbd> | Cut, copy, paste, duplicate. Paste also takes images (e.g. screenshots) and text from other apps. |
| Double-click text, or <kbd>Enter</kbd> | Type directly into the text on the label (<kbd>Esc</kbd> or <kbd>Ctrl</kbd>+<kbd>Enter</kbd> finishes) |
| Right click | Context menu: edit, arrange and lock objects; paste or add objects at the pointer |
| <kbd>Del</kbd> | Delete the selected object |
| Arrow keys | Nudge 0.5 mm (<kbd>Shift</kbd>: 5 mm) |
| <kbd>Ctrl</kbd>+scroll, <kbd>Ctrl</kbd>+<kbd>+</kbd>/<kbd>−</kbd>/<kbd>0</kbd> | Zoom in, out, fit |
| Double-click text | Edit the text |

## Documentation

- [docs/BUILDING.md](docs/BUILDING.md): requirements, building, packaging, printer access
- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md): architecture, code layout, drivers, testing
- [docs/RELEASING.md](docs/RELEASING.md): CI and the release process
- [CHANGELOG.md](CHANGELOG.md)

## License

[MIT](LICENSE)

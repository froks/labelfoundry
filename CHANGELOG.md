# Changelog

All notable changes to Labelfoundry are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- Release files are named in lower case, e.g. `labelfoundry_<version>_amd64.deb`.

## [0.1.0] - 2026-12-06

### Added

- WYSIWYG label editor: text in any installed font, QR codes, barcodes (Code 128, Code 39,
  EAN-13/8, UPC, ITF-14, Codabar), images, rectangles, ellipses and lines, with snapping,
  undo/redo and copy/paste.
- Auto length on continuous tape: the label grows with its content.
- Exact 1-bit print preview at the printer's resolution.
- Brother QL driver (QL-600 and the 720-pin QL family) over USB, with detection of the
  loaded labels, error reporting and the printer's cut options.
- CUPS driver for any CUPS queue, with media and options read from the queue.
- `.lfy` label files and autosave.
- Paste images (e.g. screenshots) and text from other apps with Ctrl+V. Objects copied in
  Labelfoundry go to the system clipboard, so they can also be pasted into another window.
- Type directly into text on the label: double-click it or press Enter.
  New text objects start in this mode.
- Locked objects are read-only: they can't be moved, edited, reordered, cut or deleted until
  unlocked. They show a dashed grey outline and a “Locked” badge, and trying to change one
  explains how to unlock it. Empty text objects are removed when editing ends.
- Hover feedback on the label: an open-hand cursor (closed while dragging) and a thin outline
  on objects you can drag; resize and rotate cursors on the handles.
- Context menu on right click: cut, copy, paste, duplicate, edit, arrange, lock and delete
  objects; paste or add objects at the pointer. Ctrl+X cuts.
- Image modes *Photo* (dither), *Logo* (threshold) and *Screenshot* (adaptive threshold that
  keeps small and grey text, thin lines and light borders). New images get the mode and
  threshold that suit them, and are resampled with area averaging, not plain scaling.
- `.deb`, `.rpm` and AppImage packages; the `.deb` and `.rpm` install a udev rule that gives
  the desktop user access to Brother printers.

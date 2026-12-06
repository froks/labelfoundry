#!/bin/sh
# Apply the bundled udev rule to printers that are already plugged in.
if command -v udevadm >/dev/null 2>&1; then
  udevadm control --reload-rules || true
  udevadm trigger --subsystem-match=usbmisc || true
fi
exit 0

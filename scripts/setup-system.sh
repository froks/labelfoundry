#!/bin/sh
# One-time system setup for building and running Labelfoundry from source (Debian/Ubuntu).
#
#   sudo scripts/setup-system.sh              build dependencies + udev rule
#   sudo scripts/setup-system.sh --deps-only  build dependencies only (used by CI)
#
# The .deb and .rpm release packages install the udev rule themselves.
set -eu

here=$(dirname "$0")

# Tauri 2 build dependencies (patchelf, file: AppImage bundling)
apt-get install -y --no-install-recommends \
  libwebkit2gtk-4.1-dev libxdo-dev librsvg2-dev libayatana-appindicator3-dev \
  build-essential patchelf file

[ "${1:-}" = "--deps-only" ] && exit 0

# Give the logged-in desktop user access to Brother label printers
install -m 644 "$here/../packaging/linux/70-labelfoundry-brother-ql.rules" /etc/udev/rules.d/
udevadm control --reload-rules
udevadm trigger --subsystem-match=usbmisc
echo "Done. /dev/usb/lp* permissions:"; ls -l /dev/usb/lp* 2>/dev/null || true

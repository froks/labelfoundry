#!/bin/sh
# One-time system setup for labelfoundry (run with sudo).
set -eu

# Tauri 2 build dependencies
apt-get install -y libwebkit2gtk-4.1-dev libxdo-dev librsvg2-dev libayatana-appindicator3-dev build-essential

# Give the logged-in desktop user access to Brother QL label printers (vendor 04f9)
cat > /etc/udev/rules.d/70-labelfoundry-brother-ql.rules <<'RULES'
# labelfoundry: allow the active session user to talk to Brother QL printers
SUBSYSTEM=="usbmisc", KERNEL=="lp*", ATTRS{idVendor}=="04f9", TAG+="uaccess"
RULES
udevadm control --reload-rules
udevadm trigger --subsystem-match=usbmisc
echo "Done. /dev/usb/lp* permissions:"; ls -l /dev/usb/lp* 2>/dev/null || true

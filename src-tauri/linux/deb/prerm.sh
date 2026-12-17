#!/bin/sh
# Unloads the launcher's AppArmor profile when the package goes; an upgrade keeps it
# (the new postinst loads the new one). Runs while the profile file is still there.
set -e
if [ "$1" = "remove" ] && [ -d /sys/kernel/security/apparmor ] &&
  command -v apparmor_parser >/dev/null 2>&1 && [ -f /etc/apparmor.d/fenek-launcher ]; then
  apparmor_parser -R /etc/apparmor.d/fenek-launcher 2>/dev/null || true
fi
exit 0

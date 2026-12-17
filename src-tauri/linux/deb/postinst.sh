#!/bin/sh
# Loads the launcher's AppArmor profile (/etc/apparmor.d/fenek-launcher) where AppArmor
# runs, so its game sandbox can make user namespaces. An older AppArmor that
# cannot read the profile restricts nothing either: the install goes on.
set -e
if [ "$1" = "configure" ] && [ -d /sys/kernel/security/apparmor ] &&
  command -v apparmor_parser >/dev/null 2>&1; then
  apparmor_parser -r -W /etc/apparmor.d/fenek-launcher 2>/dev/null || true
fi
exit 0

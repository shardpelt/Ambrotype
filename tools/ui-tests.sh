#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# The editor's UI scripts (crates/amb-gui/tests/ui), run as CI runs them, on a
# virtual screen. Build first: cargo build -p amb-gui -p amb-cli
#   tools/ui-tests.sh                                      every script, in order
#   tools/ui-tests.sh crates/amb-gui/tests/ui/smoke.js …   only these
# Every script runs, so one failure doesn't hide the others; exits 1 if any failed.
set -u
cd "$(dirname "$0")/.."
# One screen for all of them (a screen each now and then failed to start);
# -noreset, or it starts over whenever an editor closes.
if [ -z "${AMB_UI_TESTS_SCREEN:-}" ]; then
  AMB_UI_TESTS_SCREEN=1 exec xvfb-run -a -s "-screen 0 1600x1000x24 -noreset" bash tools/ui-tests.sh "$@"
fi
[ $# -gt 0 ] || set -- crates/amb-gui/tests/ui/*.js

dir=$(mktemp -d -p "${RUNNER_TEMP:-/tmp}")
trap 'rm -rf "$dir"' EXIT
target/debug/amb testimage colorchecker "$dir/test.dng"
# A second folder, for showing folders together (browse.js).
mkdir -p "$dir/more" "$dir/.eyes"
target/debug/amb testimage ramp "$dir/more/other.dng"
# A red and a pet eye (red-eye.js), hidden for the same reason as the settings below.
target/debug/amb testimage eyes "$dir/.eyes/eyes.dng"
# A raw and its JPEG twin (browse.js: "JPEG if there is one"), hidden too.
mkdir -p "$dir/.twin"
target/debug/amb testimage ramp "$dir/.twin/twin.dng"
target/debug/amb render "$dir/.twin/twin.dng" "$dir/.twin/twin.jpg" >/dev/null
# A Lightroom catalogue, for browse.js to open in place.
target/debug/amb lrcat sample "$dir/more/Sample.lrcat" "$dir/more/other.dng"
# Hidden, so the app's own thumbnails are not photos of the folder (batch-export.js).
export XDG_CONFIG_HOME="$dir/.cfg" XDG_CACHE_HOME="$dir/.cache" XDG_DATA_HOME="$dir/.data"
# No session bus: on CI's machines a service there doesn't answer, and each
# script's start waited 30 s for it (Z1-179).
export DBUS_SESSION_BUS_ADDRESS=disabled:

failed=0
for script in "$@"; do
  # Each script starts on photos without an edit: what one saved (its history
  # too) is not the next one's. The settings folder is shared.
  rm -f "$dir/test.xmp" "$dir/more/other.xmp"
  target/debug/ambrotype --ui-test "$script" "$dir/test.dng" || { echo "FAILED: $script"; failed=1; }
done
exit $failed

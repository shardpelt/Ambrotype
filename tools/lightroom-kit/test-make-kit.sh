#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# make-kit.sh must refuse an unknown session name before it creates or
# deletes anything. Run: tools/lightroom-kit/test-make-kit.sh
set -u
here="$(cd "$(dirname "$0")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fail=0
for bad in raws .. "1a-synthetic nope"; do
  kit="$tmp/kit"
  mkdir -p "$kit/raws" && touch "$kit/raws/keep.ARW"
  AMB=/bin/true "$here/make-kit.sh" "$kit" $bad >/dev/null 2>&1 && { echo "FAIL: '$bad' was accepted"; fail=1; }
  [ -f "$kit/raws/keep.ARW" ] || { echo "FAIL: '$bad' deleted the raws"; fail=1; }
  [ -e "$kit/1a-synthetic" ] && { echo "FAIL: '$bad' started building"; fail=1; }
  rm -rf "$kit"
done
# The empty name, as an argument of its own.
mkdir -p "$tmp/kit2" && touch "$tmp/kit2/keep"
AMB=/bin/true "$here/make-kit.sh" "$tmp/kit2" "" >/dev/null 2>&1 && { echo "FAIL: an empty name was accepted"; fail=1; }
[ -f "$tmp/kit2/keep" ] || { echo "FAIL: an empty name deleted the kit"; fail=1; }
[ $fail -eq 0 ] && echo "make-kit: ok"
exit $fail

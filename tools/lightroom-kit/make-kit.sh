#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build the Lightroom trial kit (docs/lightroom-trial-plan.md): download the
# CC0 raws in raws.tsv, check them, and write one folder per session with
# `amb sweep generate`.
#
#   tools/lightroom-kit/make-kit.sh <KIT-DIR> [SESSION...]
#
# Sessions: 0-check 1a-synthetic 1b-synthetic-detail 2-real 3-real-detail
# 4-lens 6-interaction 7-profiles 8-transform 9-masks, and the second round
# 10-tone-colour 11-detail-effects 12-crop-wb 13-masks-spots 14-upright
# 15-hand (all of them when none are named), and 16-own, your own photos
# copied into KIT-DIR/own, when named. Put KIT-DIR on a drive formatted
# APFS (Mac) or NTFS (Windows), not exFAT: the raws are then hard links and
# take no extra space. `amb` is found on PATH, in $AMB, or in target/release.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
kit="${1:?usage: make-kit.sh <KIT-DIR> [SESSION...]}"
shift
all_sessions=(0-check 1a-synthetic 1b-synthetic-detail 2-real 3-real-detail 4-lens 6-interaction 7-profiles 8-transform 9-masks
  10-tone-colour 11-detail-effects 12-crop-wb 13-masks-spots 14-upright 15-hand)
sessions=("$@")
[ ${#sessions[@]} -eq 0 ] && sessions=("${all_sessions[@]}")
# Check every name before anything is made or deleted: a session's folder is
# removed and rebuilt, so "raws" or ".." must never get that far.
for s in "${sessions[@]}"; do
  ok=
  for a in "${all_sessions[@]}"; do [ "$s" = "$a" ] && ok=1; done
  [ -n "$ok" ] || { echo "unknown session '$s' (sessions: ${all_sessions[*]})" >&2; exit 1; }
done

amb="${AMB:-}"
[ -z "$amb" ] && command -v amb >/dev/null && amb="$(command -v amb)"
for c in "$repo/target/release/amb" "$repo/target/release/amb.exe"; do
  [ -z "$amb" ] && [ -x "$c" ] && amb="$c"
done
[ -n "$amb" ] || { echo "amb not found: build it with cargo build --release -p amb-cli" >&2; exit 1; }

sha256() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

# The raws, downloaded once and checked.
mkdir -p "$kit/raws"
raws=()
while IFS=$'\t' read -r file sum _camera _what; do
  case "$file" in ''|'#'*) continue ;; esac
  path="$kit/raws/$file"
  if [ ! -f "$path" ] || [ "$(sha256 "$path")" != "$sum" ]; then
    echo "downloading $file"
    curl -fsSL -o "$path" "https://raw.pixls.us/getfile.php/${file%%.*}/nice/$file"
    [ "$(sha256 "$path")" = "$sum" ] || { echo "$file: checksum doesn't match" >&2; exit 1; }
  fi
  raws+=("$path")
done < "$here/raws.tsv"

global=tone,white_balance,presence,tone_curve,hsl,color_grading,calibration,effects
detail=presence,detail,effects
for s in "${sessions[@]}"; do
  out="$kit/$s"
  rm -rf "$out"
  echo "== $s"
  case "$s" in
    0-check) "$amb" sweep generate --out "$out" --groups tone --synthetic ramp "$kit/raws/2414.ARW" ;;
    1a-synthetic) "$amb" sweep generate --out "$out" --groups "$global" --synthetic ramp,hue,colorchecker ;;
    1b-synthetic-detail) "$amb" sweep generate --out "$out" --groups "$detail" --synthetic edges ;;
    2-real) "$amb" sweep generate --out "$out" --groups "$global" "${raws[@]}" ;;
    3-real-detail) "$amb" sweep generate --out "$out" --groups "$detail" "$kit/raws/3581.NEF" "$kit/raws/983.CR2" ;;
    4-lens) "$amb" sweep generate --out "$out" --groups lens "${raws[@]}" ;;
    6-interaction) "$amb" sweep generate --out "$out" --groups interaction "$kit/raws/2414.ARW" "$kit/raws/2469.PEF" ;;
    # The three colour charts, then foliage, skin-like tones and tungsten light.
    7-profiles) "$amb" sweep generate --out "$out" --groups profiles "$kit/raws/983.CR2" "$kit/raws/1516.RW2"       "$kit/raws/1993.ORF" "$kit/raws/2414.ARW" "$kit/raws/4662.CR3" "$kit/raws/3581.NEF" ;;
    # Transform on a grid, houses (4650) and planks (1516); masks only on
    # synthetic DNGs, which carry them (the plug-in can't set a raw's).
    8-transform) "$amb" sweep generate --out "$out" --groups transform,upright --synthetic edges "$kit/raws/4650.CR3" "$kit/raws/1516.RW2" ;;
    9-masks) "$amb" sweep generate --out "$out" --groups masks --synthetic flat,ramp,colorchecker,edges ;;
    # The second round (2026-12-05): what the first batches left out.
    10-tone-colour) "$amb" sweep generate --out "$out" --groups curves,bw,point_color --synthetic ramp,hue,colorchecker ;;
    11-detail-effects) "$amb" sweep generate --out "$out" --groups detail_more,effects_more,glow --synthetic edges,noise,lights,flat ;;
    12-crop-wb) "$amb" sweep generate --out "$out" --groups crop,wb_presets --synthetic edges "${raws[@]}" ;;
    13-masks-spots) "$amb" sweep generate --out "$out" --groups masks_more,spots --synthetic flat,ramp,colorchecker,edges ;;
    14-upright) "$amb" sweep generate --out "$out" --groups transform,upright --synthetic keystone ;;
    # Stand-ins for the hand tasks (red eye, HDR merge), at Lightroom's defaults.
    15-hand)
      mkdir -p "$out"
      # A manifest of plain rows, so the plug-in adds them to the catalogue
      # (and exports each as it is) for the hand tasks: red eye, HDR merge.
      echo "file,source,group,tag,value,extra" > "$out/manifest.csv"
      for p in eyes hdr-under hdr-mid hdr-over keystone; do
        "$amb" testimage "$p" "$out/$p.dng"
        echo "$p.dng,synthetic:$p,baseline,,," >> "$out/manifest.csv"
      done ;;
    # Your own photos, copied into KIT-DIR/own first (never the originals):
    # each at defaults, each Upright mode and the white balance presets.
    # Only when named.
    16-own)
      mapfile -t own < <(find "$kit/own" -type f | sort)
      "$amb" sweep generate --out "$out" --groups upright,wb_presets "${own[@]}" ;;
    *) echo "unknown session $s" >&2; exit 1 ;;
  esac
done
echo "kit ready in $kit (raws are CC0, from raw.pixls.us)"

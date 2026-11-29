// SPDX-License-Identifier: GPL-3.0-or-later
// Masks: the Polygon tool. Click the corners on the photo; click the first
// one (or double-click) to close, Backspace takes back a corner, Esc stops.
// Closing runs one add_mask polygon command, so it is one undo step.
"use strict";

const maskPoly = {
  points: [],      // corners so far (frame fractions)
  hover: null,     // the pointer (frame fractions), for the line to it
  lastClick: 0,    // time of the last corner, to tell a double-click
};
// A click this close (CSS px) to the first corner closes the outline.
const MASK_POLY_CLOSE_PX = 8;
// Two clicks on one spot within this many ms are a double-click.
const MASK_POLY_DOUBLE_MS = 400;

function maskPolyReset() {
  maskPoly.points = [];
  maskPoly.hover = null;
  maskPoly.lastClick = 0;
}

// A click while the tool is on: a corner, or the click that closes.
function maskPolyPress(pt, [px, py]) {
  const pts = maskPoly.points;
  const near = (p) => {
    const [x, y] = toCanvas(p[0], p[1]);
    return Math.hypot(px - x, py - y) <= MASK_POLY_CLOSE_PX;
  };
  const now = performance.now();
  if (pts.length >= 3 && near(pts[0])) return maskPolyClose();
  if (pts.length && now - maskPoly.lastClick < MASK_POLY_DOUBLE_MS && near(pts[pts.length - 1])) return maskPolyClose();
  maskPoly.lastClick = now;
  pts.push(pt);
  drawMasks();
}

function maskPolyHover(pt) {
  maskPoly.hover = pt;
  if (maskPoly.points.length) drawMasks();
}

// Close the outline: a new polygon mask, or a new part of the selected one.
function maskPolyClose() {
  const points = maskPoly.points.slice();
  if (points.length < 3) {
    toast(t("A polygon needs at least three corners"), true);
    return;
  }
  const cmd = { cmd: "add_mask", kind: "polygon", values: { points } };
  if (!mk.creatingNew && mk.selected != null) Object.assign(cmd, { mask: mk.selected, mode: mk.addMode });
  const fresh = mk.creatingNew || mk.selected == null;
  stopTool(false);
  created(cmd, fresh);
}

// Backspace: take back the last corner (false when there is none).
function maskPolyBack() {
  if (!maskPoly.points.length) return false;
  maskPoly.points.pop();
  drawMasks();
  return true;
}

// The outline being drawn, and the selected polygon part's.
function maskPolyDraw(line, dot, accent) {
  const p = selectedPart();
  if (mk.tool !== "polygon" && p?.kind === "polygon" && (p.points ?? []).length >= 3) {
    const pts = p.points.map(([x, y]) => toCanvas(x, y));
    line([...pts, pts[0]]);
    for (const q of pts) dot(q, "#fff", 3);
  }
  if (mk.tool !== "polygon" || !maskPoly.points.length) return;
  const pts = maskPoly.points.map(([x, y]) => toCanvas(x, y));
  line(pts);
  if (maskPoly.hover) line([pts[pts.length - 1], toCanvas(maskPoly.hover[0], maskPoly.hover[1])], [5, 5]);
  pts.forEach((q, i) => dot(q, i === 0 ? accent : "#fff", i === 0 && pts.length >= 3 ? 6 : 4));
}

function wireMaskPolygon() {
  // A double-click the timing missed still closes (its clicks added the
  // same corner twice: take the copy back first).
  $("mask-canvas").addEventListener("dblclick", () => {
    if (mk.tool !== "polygon") return;
    const pts = maskPoly.points;
    while (pts.length > 1 && Math.hypot(pts[pts.length - 1][0] - pts[pts.length - 2][0], pts[pts.length - 1][1] - pts[pts.length - 2][1]) < 1e-4) pts.pop();
    if (pts.length >= 3) maskPolyClose();
  });
}

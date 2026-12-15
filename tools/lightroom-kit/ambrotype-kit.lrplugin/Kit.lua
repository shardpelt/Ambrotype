-- SPDX-License-Identifier: GPL-3.0-or-later
-- What the plug-in does that needs no Lightroom: reading a kit folder's
-- manifest and sidecars, choosing what to apply for each step, and the
-- export settings. Plain Lua 5.1, so tools/lightroom-kit/test-plugin.lua can
-- test it outside Lightroom.

local Kit = {}

-- The rows of a kit's manifest.csv (`amb sweep generate`): file, source,
-- group, tag, value, extra. Fields aren't quoted; only `source`, a path,
-- could hold a comma, so it takes whatever is left in the middle.
function Kit.parseManifest(text)
  local rows = {}
  local first = true
  for line in (text .. "\n"):gmatch("([^\n]*)\n") do
    line = line:gsub("\r$", "")
    if first then
      first = false
    elseif line ~= "" then
      local f = {}
      for field in (line .. ","):gmatch("([^,]*),") do
        f[#f + 1] = field
      end
      if #f >= 6 then
        local n = #f
        rows[#rows + 1] = {
          file = f[1],
          source = table.concat(f, ",", 2, n - 4),
          group = f[n - 3],
          tag = f[n - 2],
          value = f[n - 1],
          extra = f[n],
        }
      end
    end
  end
  return rows
end

-- A setting's value as Lightroom takes it: a number, true/false, or text.
function Kit.value(text)
  if text == "True" then
    return true
  elseif text == "False" then
    return false
  end
  return tonumber(text) or text
end

local ENTITIES = { amp = "&", lt = "<", gt = ">", quot = '"', apos = "'" }

-- XML text as plain text (`B&amp;W 01` is `B&W 01`).
local function unescape(text)
  return (text:gsub("&(%a+);", ENTITIES))
end

-- The develop settings in a kit sidecar: `crs:Name="value"` attributes.
-- HasSettings only marks the sidecar as having some, so it's left out.
-- ProcessVersion stays text ("15.4"), as Lightroom holds it. A profile's
-- look is a struct, `<crs:Look>` with its Name and Amount: a table here,
-- empty for none.
function Kit.parseSidecar(text)
  local settings = {}
  local look = text:match("<crs:Look>(.-)</crs:Look>")
  if look then
    settings.Look = {}
    for name, value in look:gmatch('crs:([%w_]+)="([^"]*)"') do
      settings.Look[name] = Kit.value(unescape(value))
    end
    text = text:gsub("<crs:Look>.-</crs:Look>", "")
  end
  for name, value in text:gmatch('crs:([%w_]+)="([^"]*)"') do
    value = unescape(value)
    if name == "ProcessVersion" then
      settings[name] = value
    elseif name ~= "HasSettings" then
      settings[name] = Kit.value(value)
    end
  end
  return settings
end

-- The table to apply for one step, so the photo ends up as if it had been
-- imported with that step's sidecar: the step's own settings, plus the
-- starting value of anything an earlier step changed and this one doesn't
-- set. `touched` collects what has been changed so far. Temperature and Tint
-- are left to the white balance unless it is Custom (As Shot sets them).
function Kit.stepSettings(settings, touched, start)
  local t = {}
  for k, v in pairs(settings) do
    t[k] = v
  end
  for k in pairs(touched) do
    if t[k] == nil and start[k] ~= nil and k ~= "Temperature" and k ~= "Tint" then
      t[k] = start[k]
    end
  end
  if t.WhiteBalance == nil or t.WhiteBalance == "Custom" then
    for _, k in ipairs { "Temperature", "Tint" } do
      if t[k] == nil and touched[k] and start[k] ~= nil then
        t[k] = start[k]
      end
    end
  end
  for k in pairs(t) do
    touched[k] = true
  end
  return t
end

-- A copy of a value, tables and all.
function Kit.copy(v)
  if type(v) ~= "table" then
    return v
  end
  local t = {}
  for k, x in pairs(v) do
    t[k] = Kit.copy(x)
  end
  return t
end

-- Lightroom takes a look only whole, as it holds one itself: given only a
-- name (and UUID) it drops it (2026-12-04). So a step's look is the one
-- remembered from Lightroom under that name (RememberLooks.lua), at the
-- step's Amount. An empty look stays empty: it clears the photo's (a camera
-- profile step). Returns the settings, or nil and the name not remembered.
function Kit.withLook(settings, remembered)
  local want = settings.Look
  if type(want) ~= "table" or want.Name == nil then
    return settings
  end
  local known = remembered and remembered[want.Name]
  if type(known) ~= "table" then
    return nil, want.Name
  end
  local t = {}
  for k, v in pairs(settings) do
    t[k] = v
  end
  t.Look = Kit.copy(known)
  t.Look.Amount = want.Amount or 1
  return t
end

-- A list setting as the manifest names it: a kit mask list by its first
-- correction's name, a curve as "x/y x/y …" (Lightroom holds it as x, y,
-- x, y, …), anything else (spots, Point Color) by its length.
function Kit.listText(v)
  if type(v[1]) == "table" and v[1].CorrectionName then
    return v[1].CorrectionName
  end
  if type(v[1]) == "number" then
    local out = {}
    for i = 1, #v - 1, 2 do
      out[#out + 1] = string.format("%g/%g", v[i], v[i + 1])
    end
    return table.concat(out, " ")
  end
  return #v .. " items"
end

local function same(a, b)
  if type(a) == "number" and type(b) == "number" then
    return math.abs(a - b) <= 1e-4 * math.max(1, math.abs(a))
  end
  -- A list a DNG carries (a kit mask, curve, spots): Lightroom kept it if it
  -- still reads as the manifest names it.
  if type(a) == "string" and type(b) == "table" then
    return Kit.listText(b) == a
  end
  -- A look: the same profile at the same Amount; an empty one is none.
  if type(a) == "table" then
    if a.Name == nil then
      return b == nil or (type(b) == "table" and b.Name == nil)
    end
    return type(b) == "table" and a.Name == b.Name and same(a.Amount or 1, b.Amount or 1)
  end
  return a == b
end

-- Settings Lightroom holds differently from what was asked, sorted by name:
-- { name, wanted, got } each.
function Kit.differences(wanted, got)
  local out = {}
  for k, v in pairs(wanted) do
    if not same(v, got[k]) then
      out[#out + 1] = { k, v, got[k] }
    end
  end
  table.sort(out, function(a, b) return a[1] < b[1] end)
  return out
end

-- The three export presets of the trial plan.
Kit.FORMATS = {
  { id = "tiff-full", ext = "tif", title = "amb full TIFF16: TIFF, ProPhoto RGB, 16 bits, full size" },
  { id = "tiff-1024", ext = "tif", title = "amb 1024 TIFF16: the same, long edge 1024 px" },
  { id = "jpeg-full", ext = "jpg", title = "amb full JPEG: JPEG 95, sRGB, full size" },
}

function Kit.format(id)
  for _, f in ipairs(Kit.FORMATS) do
    if f.id == id then
      return f
    end
  end
  return Kit.FORMATS[1]
end

-- The format the trial plan uses for a session folder (2-real, 4-lens, …).
function Kit.defaultFormat(session)
  if session:find("^[2678]%-") or session:find("^1[246]%-") then
    return "tiff-1024"
  elseif session:find("^4%-") then
    return "jpeg-full"
  end
  return "tiff-full"
end

-- Export settings for one file named `name` (no extension) in `folder`.
-- The keys are the ones Lightroom writes in its own export presets; a
-- 0-check run confirms them against an export made by hand.
function Kit.exportSettings(id, folder, name)
  local s = {
    LR_export_destinationType = "specificFolder",
    LR_export_destinationPathPrefix = folder,
    LR_export_useSubfolder = false,
    LR_collisionHandling = "overwrite",
    LR_renamingTokensOn = true,
    LR_tokens = "{{custom_token}}",
    LR_tokenCustomString = name,
    LR_extensionCase = "lowercase",
    LR_outputSharpeningOn = false,
    LR_minimizeEmbeddedMetadata = false,
    LR_embeddedMetadataOption = "all",
    LR_removeLocationMetadata = false,
    LR_useWatermark = false,
    LR_reimportExportedPhoto = false,
    LR_size_doConstrain = false,
  }
  if id == "jpeg-full" then
    s.LR_format = "JPEG"
    s.LR_jpeg_quality = 0.95
    s.LR_jpeg_useLimitSize = false
    s.LR_export_colorSpace = "sRGB"
    s.LR_export_bitDepth = 8
  else
    s.LR_format = "TIFF"
    s.LR_tiff_compressionMethod = "compressionMethod_ZIP"
    s.LR_export_colorSpace = "ProPhotoRGB"
    s.LR_export_bitDepth = 16
  end
  if id == "tiff-1024" then
    s.LR_size_doConstrain = true
    s.LR_size_resizeType = "longEdge"
    s.LR_size_maxWidth = 1024
    s.LR_size_maxHeight = 1024
    s.LR_size_units = "pixels"
    s.LR_size_doNotEnlarge = true
  end
  return s
end

-- The file name without its extension.
function Kit.stem(file)
  return (file:gsub("%.[^./\\]*$", ""))
end

-- One line of the log: fields joined by commas (commas inside become ;).
function Kit.logLine(fields)
  local out = {}
  for i, f in ipairs(fields) do
    out[i] = tostring(f):gsub("[,\r\n]", ";")
  end
  return table.concat(out, ",") .. "\n"
end

-- A setting's value for the log: a look as its name and Amount.
local function show(v)
  if type(v) == "table" then
    return v.Name and string.format("%s %g%%", v.Name, (v.Amount or 1) * 100) or "none"
  end
  return tostring(v)
end

-- A value for the resolved field: a table's values in order.
local function flat(v)
  if type(v) ~= "table" then
    return tostring(v)
  end
  local out = {}
  for i, x in ipairs(v) do
    out[i] = flat(x)
  end
  return "[" .. table.concat(out, " ") .. "]"
end

-- What Lightroom worked out for a step, for the log: the white balance's
-- Temperature and Tint (a preset's, or As Shot's), and any Upright analysis
-- it holds.
function Kit.resolved(s)
  local out = {}
  for _, k in ipairs { "Temperature", "Tint" } do
    if s[k] ~= nil then
      out[#out + 1] = k .. "=" .. tostring(s[k])
    end
  end
  local names = {}
  for k in pairs(s) do
    if k:find("^Upright") then
      names[#names + 1] = k
    end
  end
  table.sort(names)
  for _, k in ipairs(names) do
    out[#out + 1] = k .. "=" .. flat(s[k])
  end
  return table.concat(out, "; ")
end

-- The differences as one field: Name wanted→got; …
function Kit.describe(diffs)
  local out = {}
  for i, d in ipairs(diffs) do
    out[i] = string.format("%s %s→%s", d[1], show(d[2]), show(d[3]))
  end
  return table.concat(out, "; ")
end

-- What both commands ask before they change anything in the open catalogue:
-- which catalogue, and which photo (nil when the command adds its own).
function Kit.confirmText(catalogPath, photoName)
  local what = photoName
      and ("It will move every Develop slider of the selected photo " .. photoName .. ", and put each back.")
    or "It will add the kit's photos to this catalogue and apply thousands of Develop steps to them (one history entry each); nothing removes them afterwards."
  return "Change the open catalogue?",
    string.format("Catalogue: %s\n\n%s\n\nA new, empty catalogue is safest: File → New Catalog first.", tostring(catalogPath), what)
end

return Kit

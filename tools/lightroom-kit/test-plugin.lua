-- SPDX-License-Identifier: GPL-3.0-or-later
-- Tests for the Lightroom Classic plug-in, outside Lightroom: Kit.lua on its
-- own, then the two menu commands against a stand-in for Lightroom's API that
-- behaves as the plug-in expects (it doesn't render; an export is an empty
-- file). It catches mistakes in the plug-in's own logic; whether Lightroom
-- agrees is what the 0-check run is for.
--
--   lua5.1 tools/lightroom-kit/test-plugin.lua [SESSION-DIR]
--
-- LuaJIT runs it as well, on Windows too (winget install DEVCOM.LuaJIT).
--
-- With a session folder (made by make-kit.sh or `amb sweep generate`), the
-- session test also runs on a copy of its manifest and sidecars.

local here = arg[0]:match("^(.*)[/\\]") or "."
local plugin = here .. "/ambrotype-kit.lrplugin"
package.path = plugin .. "/?.lua;" .. package.path
local Kit = require "Kit"

local failures = 0
local function check(cond, what)
  if not cond then
    failures = failures + 1
    print("FAIL: " .. what)
  end
end

local function readFile(path)
  local f = io.open(path, "rb")
  if not f then
    return nil
  end
  local s = f:read("*a")
  f:close()
  return s
end

local function writeFile(path, text)
  local f = assert(io.open(path, "wb"))
  f:write(text)
  f:close()
end

local function exists(path)
  local f = io.open(path, "rb")
  if f then
    f:close()
  end
  return f ~= nil
end

-- Folders through the shell: cmd.exe on Windows, else a POSIX shell, so the
-- test runs on the owner's PC as well as in CI.
local windows = package.config:sub(1, 1) == "\\"

local function mkdirs(p)
  if windows then
    os.execute('mkdir "' .. p:gsub("/", "\\") .. '" 2>nul')
  else
    os.execute("mkdir -p '" .. p .. "'")
  end
end

local function rmrf(p)
  if windows then
    os.execute('rmdir /s /q "' .. p:gsub("/", "\\") .. '" 2>nul')
  else
    os.execute("rm -rf '" .. p .. "'")
  end
end

local function count(t)
  local n = 0
  for _ in pairs(t) do
    n = n + 1
  end
  return n
end

-- Kit.lua -------------------------------------------------------------------

do
  local rows = Kit.parseManifest("file,source,group,tag,value,extra\r\n" ..
    "a__baseline.ARW,/k/my, raws/a.ARW,baseline,,,\r\n" ..
    "a__VignetteMidpoint_p25.ARW,/k/my, raws/a.ARW,lens,VignetteMidpoint,25,VignetteAmount=100\n")
  check(#rows == 2, "two manifest rows")
  check(rows[1].source == "/k/my, raws/a.ARW", "a comma in the source path: " .. tostring(rows[1].source))
  check(rows[1].group == "baseline" and rows[1].tag == "" and rows[1].value == "", "the baseline row's empty fields")
  check(rows[2].tag == "VignetteMidpoint" and rows[2].value == "25" and rows[2].extra == "VignetteAmount=100", "a step row")

  check(Kit.value("+1") == 1 and Kit.value("-0.5") == -0.5, "signed numbers")
  check(Kit.value("True") == true and Kit.value("As Shot") == "As Shot", "booleans and text")

  local s = Kit.parseSidecar('<x crs:HasSettings="True"\n crs:Exposure2012="+1"\n crs:WhiteBalance="As Shot"/>')
  check(s.HasSettings == nil and s.Exposure2012 == 1 and s.WhiteBalance == "As Shot", "a sidecar's settings")
  s = Kit.parseSidecar('<x crs:ProcessVersion="15.4"\n crs:Exposure2012="+1"/>')
  check(s.ProcessVersion == "15.4", "the process version stays text, as Lightroom holds it")

  local start = { Exposure2012 = 0, Contrast2012 = 0, WhiteBalance = "As Shot", Temperature = 5200, Tint = 4 }
  local touched = {}
  local t = Kit.stepSettings({ Exposure2012 = 1, WhiteBalance = "As Shot" }, touched, start)
  check(t.Exposure2012 == 1 and t.Contrast2012 == nil, "the first step is only its own settings")
  t = Kit.stepSettings({ Contrast2012 = 50, WhiteBalance = "As Shot" }, touched, start)
  check(t.Contrast2012 == 50 and t.Exposure2012 == 0, "an earlier step's setting goes back to its start")
  t = Kit.stepSettings({ Temperature = 6500, WhiteBalance = "Custom" }, touched, start)
  check(t.Temperature == 6500 and t.Contrast2012 == 0, "a custom white balance")
  t = Kit.stepSettings({ Exposure2012 = 2, WhiteBalance = "As Shot" }, touched, start)
  check(t.Temperature == nil and t.WhiteBalance == "As Shot", "As Shot sets Temperature itself")
  t = Kit.stepSettings({}, touched, start)
  check(t.WhiteBalance == "As Shot" and t.Temperature == nil and t.Exposure2012 == 0, "back to the start")

  local d = Kit.differences({ A = 1, B = 2, C = "x" }, { A = 1.00001, B = 3, C = "x" })
  check(#d == 1 and d[1][1] == "B", "differences beyond rounding")
  local masks = { { CorrectionName = "Radial feather 50", LocalExposure2012 = -0.25 } }
  d = Kit.differences({ MaskGroupBasedCorrections = "Radial feather 50" }, { MaskGroupBasedCorrections = masks })
  check(#d == 0, "a kit mask Lightroom kept")
  d = Kit.differences({ MaskGroupBasedCorrections = "Radial feather 50" }, { MaskGroupBasedCorrections = { { CorrectionName = "Mask 1" } } })
  check(#d == 1, "a kit mask Lightroom renamed or dropped")

  check(Kit.defaultFormat("2-real") == "tiff-1024" and Kit.defaultFormat("4-lens") == "jpeg-full"
    and Kit.defaultFormat("0-check") == "tiff-full" and Kit.defaultFormat("6-interaction") == "tiff-1024"
    and Kit.defaultFormat("7-profiles") == "tiff-1024" and Kit.defaultFormat("8-transform") == "tiff-1024"
    and Kit.defaultFormat("9-masks") == "tiff-full",
    "each session's export preset")

  -- A profile's look, as amb writes it: a struct with its name and Amount.
  s = Kit.parseSidecar('<rdf:Description crs:HasSettings="True"\n crs:CameraProfile="Adobe Standard"\n'
    .. ' crs:ConvertToGrayscale="True">\n <crs:Look>\n  <rdf:Description\n     crs:Amount="0.5"\n'
    .. '     crs:Name="B&amp;W 01"/>\n </crs:Look>\n</rdf:Description>')
  check(type(s.Look) == "table" and s.Look.Name == "B&W 01" and s.Look.Amount == 0.5, "a sidecar's look")
  check(s.Name == nil and s.Amount == nil and s.CameraProfile == "Adobe Standard" and s.ConvertToGrayscale == true,
    "the look's fields stay in the look")
  s = Kit.parseSidecar('<x crs:CameraProfile="Camera Standard">\n <crs:Look>\n  <rdf:Description/>\n </crs:Look>\n</x>')
  check(type(s.Look) == "table" and next(s.Look) == nil, "an empty look: none")

  local remembered = { ["B&W 01"] = { Name = "B&W 01", Amount = 1, UUID = "U", Parameters = { LookTable = "T" } } }
  local w = Kit.withLook({ Look = { Name = "B&W 01", Amount = 1.5 }, Exposure2012 = 0 }, remembered)
  check(w and w.Look.UUID == "U" and w.Look.Parameters.LookTable == "T" and w.Look.Amount == 1.5 and w.Exposure2012 == 0,
    "a look is the remembered one at the step's Amount")
  check(remembered["B&W 01"].Amount == 1, "the remembered look isn't changed")
  local none, missing = Kit.withLook({ Look = { Name = "Vintage 01" } }, remembered)
  check(none == nil and missing == "Vintage 01", "a look not remembered")
  check(Kit.withLook({ Look = {} }, remembered).Look.Name == nil, "an empty look stays empty")

  d = Kit.differences({ Look = { Name = "B&W 01", Amount = 1.5 } }, { Look = { Name = "B&W 01", Amount = 1.5, UUID = "U" } })
  check(#d == 0, "a look held as asked")
  d = Kit.differences({ Look = { Name = "B&W 01", Amount = 1.5 }, CameraProfile = "Adobe Standard" }, { CameraProfile = "Adobe Standard" })
  check(#d == 1 and Kit.describe(d) == "Look B&W 01 150%→nil", "a look dropped: " .. Kit.describe(d))
  check(#Kit.differences({ Look = {} }, {}) == 0, "no look asked, none held")
  check(Kit.describe(Kit.differences({ Look = {} }, { Look = { Name = "Adobe Color", Amount = 1 } })) == "Look none→Adobe Color 100%",
    "a look left on")
  local e = Kit.exportSettings("tiff-1024", "/out", "a__x")
  check(e.LR_format == "TIFF" and e.LR_export_bitDepth == 16 and e.LR_size_maxWidth == 1024
    and e.LR_tokenCustomString == "a__x" and e.LR_export_destinationPathPrefix == "/out", "export settings")
  check(Kit.exportSettings("jpeg-full", "/o", "n").LR_export_colorSpace == "sRGB", "JPEG in sRGB")
  check(Kit.stem("a__Exposure2012_m0.5.ARW") == "a__Exposure2012_m0.5", "a file's stem")
end

-- A stand-in for Lightroom ----------------------------------------------------

local LR = {}
local mocks = {}
function import(name) -- luacheck: ignore (Lightroom's global)
  return assert(mocks[name], "no stand-in for " .. name)
end

-- A raw as Lightroom shows it right after import: its raw defaults.
local function rawDefaults()
  return { WhiteBalance = "As Shot", Temperature = 5200, Tint = 4, Exposure2012 = 0, Contrast2012 = 0,
    Sharpness = 40, ColorNoiseReduction = 25, LuminanceSmoothing = 0, LensProfileEnable = 1,
    AutoLateralCA = 0, PostCropVignetteAmount = 0, GrainAmount = 0, VignetteAmount = 0, VignetteMidpoint = 50 }
end

local function newPhoto(path)
  local photo = { path = path, settings = rawDefaults() }
  -- A DNG's own settings, as Lightroom reads them on import.
  if path:lower():find("%.dng$") then
    local xmp = readFile(path) or ""
    for k, v in pairs(Kit.parseSidecar(xmp)) do
      photo.settings[k] = v
    end
    -- Its masks, as Lightroom holds them: a list of corrections.
    local masks = xmp:match("<crs:MaskGroupBasedCorrections>(.-)</crs:MaskGroupBasedCorrections>")
    if masks then
      photo.settings.MaskGroupBasedCorrections = { { CorrectionName = masks:match('crs:CorrectionName="([^"]*)"') } }
    end
    -- Its other lists: a curve as x, y, x, y, …; spots and Point Color
    -- swatches one table each.
    for name, body in xmp:gmatch("<crs:(%w+)>%s*<rdf:Seq>(.-)</rdf:Seq>%s*</crs:%1>") do
      if name:find("^ToneCurve") then
        local points = {}
        for x, y in body:gmatch("<rdf:li>(%d+), (%d+)</rdf:li>") do
          points[#points + 1], points[#points + 2] = tonumber(x), tonumber(y)
        end
        photo.settings[name] = points
      elseif name ~= "MaskGroupBasedCorrections" then
        local items = {}
        local marker = name == "RetouchAreas" and 'crs:SpotType="' or "<rdf:li>"
        for _ in body:gmatch(marker) do
          items[#items + 1] = {}
        end
        photo.settings[name] = items
      end
    end
  end
  function photo:applyDevelopSettings(s)
    assert(LR.writing, "applyDevelopSettings outside withWriteAccessDo")
    for k, v in pairs(s) do
      self.settings[k] = v
    end
    if s.WhiteBalance == "As Shot" then
      self.settings.Temperature, self.settings.Tint = 5200, 4
    elseif s.Temperature and not s.WhiteBalance then
      self.settings.WhiteBalance = "Custom"
    end
    LR.applies = LR.applies + 1
  end
  function photo:getFormattedMetadata()
    return path:match("([^/]*)$")
  end
  function photo:getDevelopSettings()
    local copy = {}
    for k, v in pairs(self.settings) do
      copy[k] = v
    end
    return copy
  end
  function photo:getRawMetadata(key)
    assert(key == "path")
    return self.path
  end
  return photo
end

local function resetLightroom(dialogFolder)
  LR.photos, LR.exports, LR.messages, LR.applies, LR.writing = {}, {}, {}, 0, false
  LR.confirms, LR.answer = {}, "ok"
  LR.dialogFolder = dialogFolder
  LR.catalog = {}
  function LR.catalog:findPhotoByPath(path)
    return LR.photos[path]
  end
  function LR.catalog:addPhoto(path)
    assert(LR.writing, "addPhoto outside withWriteAccessDo")
    assert(exists(path), "addPhoto of a missing file " .. path)
    LR.photos[path] = newPhoto(path)
    return LR.photos[path]
  end
  function LR.catalog:withWriteAccessDo(_, fn)
    LR.writing = true
    fn()
    LR.writing = false
  end
  function LR.catalog:getPath()
    return "/lr/Test Catalog.lrcat"
  end
  function LR.catalog:getTargetPhoto()
    return LR.target
  end
  function LR.catalog:getTargetPhotos()
    return LR.targets or {}
  end
end

local factory = setmetatable({}, { __index = function() return function(_, t) return t end end })
mocks.LrView = { osFactory = function() return factory end, bind = function(k) return k end }
mocks.LrBinding = { makePropertyTable = function() return {} end }
mocks.LrFunctionContext = { postAsyncTaskWithContext = function(_, fn) fn({}) end }
mocks.LrTasks = { pcall = pcall, sleep = function() end }
mocks.LrApplication = { activeCatalog = function() return LR.catalog end, versionString = function() return "test" end }
mocks.LrApplicationView = { switchToModule = function() end }
LR.prefs = {}
mocks.LrPrefs = { prefsForPlugin = function() return LR.prefs end }
mocks.LrDialogs = {
  runOpenPanel = function() return { LR.dialogFolder } end,
  runSavePanel = function() return LR.savePath end,
  presentModalDialog = function() return "ok" end,
  attachErrorDialogToFunctionContext = function() end,
  confirm = function(title, text)
    LR.confirms[#LR.confirms + 1] = title .. "\n" .. text
    return LR.answer
  end,
  message = function(title, text) LR.messages[#LR.messages + 1] = title .. ": " .. tostring(text) end,
}
mocks.LrProgressScope = function()
  return { isCanceled = function() return false end, setCaption = function() end,
    setPortionComplete = function() end, done = function() end }
end
mocks.LrPathUtils = {
  child = function(a, b) return a .. "/" .. b end,
  parent = function(p) return p:match("^(.*)/[^/]*$") end,
  leafName = function(p) return p:match("([^/]*)$") end,
}
mocks.LrFileUtils = {
  exists = exists,
  createAllDirectories = mkdirs,
}
mocks.LrExportSession = function(t)
  return {
    doExportOnCurrentTask = function()
      local s = t.exportSettings
      local photo = t.photosToExport[1]
      local ext = s.LR_format == "JPEG" and "jpg" or "tif"
      writeFile(s.LR_export_destinationPathPrefix .. "/" .. s.LR_tokenCustomString .. "." .. ext, "")
      LR.exports[s.LR_tokenCustomString] = photo:getDevelopSettings()
    end,
  }
end

local tmp = (os.getenv("TMPDIR") or os.getenv("TEMP") or "/tmp") .. "/amb-lrplugin-test-" .. tostring(os.time()) .. "-" .. tostring(math.random(1e6))
rmrf(tmp)
mkdirs(tmp)

-- A session folder: manifest.csv, the raws' links (empty files here), their
-- sidecars and the synthetic DNGs.
local function sidecar(settings)
  local lines = { '<x:xmpmeta xmlns:x="adobe:ns:meta/">', ' <rdf:Description', '     crs:HasSettings="True"' }
  local names = {}
  for k in pairs(settings) do
    names[#names + 1] = k
  end
  table.sort(names)
  for _, k in ipairs(names) do
    lines[#lines + 1] = string.format('     crs:%s="%s"', k, tostring(settings[k]))
  end
  return table.concat(lines, "\n") .. "/>\n</x:xmpmeta>\n"
end

local function makeSession(dir)
  mkdirs(dir)
  local base = { WhiteBalance = "As Shot", Sharpness = 0, LuminanceSmoothing = 0, ColorNoiseReduction = 0,
    LensProfileEnable = 0, AutoLateralCA = 0, PostCropVignetteAmount = 0, GrainAmount = 0 }
  local lines = { "file,source,group,tag,value,extra" }
  local function step(stem, ext, source, group, tag, value, extra)
    local s = {}
    for k, v in pairs(base) do
      s[k] = v
    end
    for k, v in pairs(extra or {}) do
      s[k] = v
    end
    if tag ~= "" then
      s[tag] = value
    end
    local ex = {}
    for k, v in pairs(extra or {}) do
      if k ~= "WhiteBalance" then
        ex[#ex + 1] = k .. "=" .. tostring(v)
      end
    end
    lines[#lines + 1] = table.concat({ stem .. "." .. ext, source, group, tag, value and tostring(value) or "", table.concat(ex, ";") }, ",")
    if source:find("^synthetic:") then
      writeFile(dir .. "/" .. stem .. "." .. ext, "DNG bytes\0" .. sidecar(s))
    else
      writeFile(dir .. "/" .. stem .. "." .. ext, "")
      writeFile(dir .. "/" .. stem .. ".xmp", sidecar(s))
    end
  end
  step("2414__baseline", "ARW", "/k/raws/2414.ARW", "baseline", "")
  step("2414__Exposure2012_p1", "ARW", "/k/raws/2414.ARW", "tone", "Exposure2012", 1)
  step("2414__Temperature_p6500", "ARW", "/k/raws/2414.ARW", "white_balance", "Temperature", 6500, { WhiteBalance = "Custom" })
  step("2414__Contrast2012_p50", "ARW", "/k/raws/2414.ARW", "tone", "Contrast2012", 50)
  step("2414__VignetteMidpoint_p25", "ARW", "/k/raws/2414.ARW", "lens", "VignetteMidpoint", 25, { VignetteAmount = 100 })
  step("2414__Sharpness_p50", "ARW", "/k/raws/2414.ARW", "detail", "Sharpness", 50)
  step("983__baseline", "CR2", "/k/my, raws/983.CR2", "baseline", "")
  step("983__Exposure2012_m1", "CR2", "/k/my, raws/983.CR2", "tone", "Exposure2012", -1)
  step("ramp__baseline", "dng", "synthetic:ramp", "baseline", "")
  step("ramp__Exposure2012_p1", "dng", "synthetic:ramp", "tone", "Exposure2012", 1)
  writeFile(dir .. "/manifest.csv", table.concat(lines, "\n") .. "\n")
end

local function runSession(dir, label)
  local name = dir:match("([^/]*)$")
  local out = dir:match("^(.*)/[^/]*$") .. "/lr-out/" .. name
  local rows = Kit.parseManifest(readFile(dir .. "/manifest.csv"))
  resetLightroom(dir)
  dofile(plugin .. "/RunSession.lua")
  local exports, photos = LR.exports, LR.photos
  local made = 0
  for _, row in ipairs(rows) do
    local stem = Kit.stem(row.file)
    local ext = Kit.defaultFormat(name) == "jpeg-full" and "jpg" or "tif"
    if exists(out .. "/" .. stem .. "." .. ext) then
      made = made + 1
    end
    -- Each export holds its step's value, and nothing an earlier step set.
    local got = LR.exports[stem]
    if got and row.tag ~= "" then
      local v = got[row.tag]
      -- A look or a list is a table; the step's value names it.
      if type(v) == "table" then
        v = v.Name or Kit.listText(v)
      end
      check(v == Kit.value(row.value), label .. ": " .. stem .. " exported with " .. tostring(v))
    end
  end
  check(made == #rows, label .. ": " .. made .. " of " .. #rows .. " exported")
  check(count(LR.exports) == #rows, label .. ": one export per row")
  local log = readFile(out .. "/kit-log.csv") or ""
  local logged = 0
  for line in log:gmatch("[^\n]+") do
    if line:find(",ok,") then
      logged = logged + 1
    end
  end
  check(logged == #rows, label .. ": " .. logged .. " ok lines in the log\n" .. log)
  check(#LR.messages == 1 and LR.messages[1]:find(#rows .. " exported, 0 already there, 0 with a problem", 1, true),
    label .. ": the closing message: " .. tostring(LR.messages[1]))

  check(#LR.confirms == 1 and LR.confirms[1]:find("/lr/Test Catalog.lrcat", 1, true),
    label .. ": it asks first, naming the catalogue: " .. tostring(LR.confirms[1]))

  -- Saying no changes nothing.
  resetLightroom(dir)
  LR.answer = "cancel"
  dofile(plugin .. "/RunSession.lua")
  check(LR.applies == 0 and count(LR.photos) == 0 and count(LR.exports) == 0, label .. ": cancel touches nothing")

  -- Running it again skips what's there.
  resetLightroom(dir)
  dofile(plugin .. "/RunSession.lua")
  check(count(LR.exports) == 0, label .. ": nothing exported twice")
  check(LR.messages[1] and LR.messages[1]:find("0 exported, " .. #rows .. " already there", 1, true),
    label .. ": the second run's message: " .. tostring(LR.messages[1]))
  return exports, photos
end

do
  local dir = tmp .. "/kit/2-real"
  makeSession(dir)
  local e, photos = runSession(dir, "made-up session")
  check(e["2414__Exposure2012_p1"].Sharpness == 0, "the baseline's Sharpness 0, not the raw default")
  check(e["2414__Contrast2012_p50"].Exposure2012 == 0, "Exposure back to 0 after its step")
  check(e["2414__Contrast2012_p50"].WhiteBalance == "As Shot" and e["2414__Contrast2012_p50"].Temperature == 5200,
    "white balance back to As Shot after the Temperature step")
  check(e["2414__Temperature_p6500"].WhiteBalance == "Custom", "the Temperature step is Custom")
  check(e["2414__VignetteMidpoint_p25"].VignetteAmount == 100, "a step's extra setting")
  check(e["2414__Sharpness_p50"].VignetteAmount == 0 and e["2414__Sharpness_p50"].VignetteMidpoint == 50,
    "the extra setting and the swept one back to their start")
  check(e["983__Exposure2012_m1"].Exposure2012 == -1, "the second raw, from a path with a comma")
  check(e["ramp__Exposure2012_p1"].Exposure2012 == 1, "a synthetic DNG's own settings")
  local raw = photos[dir .. "/2414__baseline.ARW"]
  check(raw and raw.settings.Exposure2012 == 0 and raw.settings.Contrast2012 == 0 and raw.settings.Sharpness == 0,
    "the raw is left at its baseline")
  check(photos[dir .. "/2414__Exposure2012_p1.ARW"] == nil, "only the baseline file of a raw is added")
end

if arg[1] then
  local copy = tmp .. "/given/" .. arg[1]:gsub("/+$", ""):match("([^/]*)$")
  mkdirs(copy)
  local rows = Kit.parseManifest(assert(readFile(arg[1] .. "/manifest.csv"), "no manifest.csv in " .. arg[1]))
  writeFile(copy .. "/manifest.csv", readFile(arg[1] .. "/manifest.csv"))
  -- Each look a sidecar names, as if remembered from Lightroom (a profiles session).
  local looks = {}
  for _, row in ipairs(rows) do
    local stem = Kit.stem(row.file)
    -- A DNG's settings are inside it; a raw's contents don't matter here.
    local dng = row.file:lower():find("%.dng$")
    writeFile(copy .. "/" .. row.file, dng and readFile(arg[1] .. "/" .. row.file) or "")
    local xmp = readFile(arg[1] .. "/" .. stem .. ".xmp")
    if xmp then
      writeFile(copy .. "/" .. stem .. ".xmp", xmp)
      local name = (Kit.parseSidecar(xmp).Look or {}).Name
      if name then
        looks[name] = { Name = name, Amount = 1, UUID = "stand-in " .. name }
      end
    end
  end
  LR.prefs = { looks = looks }
  runSession(copy, arg[1])
  LR.prefs = {}
end

-- Profiles: remember Lightroom's looks, then a session that uses them -------

do
  resetLightroom(tmp)
  local vintage = newPhoto(tmp .. "/a.CR2")
  vintage.settings.Look = { Name = "Vintage 01", Amount = 1, UUID = "U1", Parameters = { RGBTable = "T1" } }
  local plain = newPhoto(tmp .. "/b.CR2")
  plain.settings.CameraProfile = "Camera Standard"
  LR.targets = { vintage, plain }
  dofile(plugin .. "/RememberLooks.lua")
  local looks = LR.prefs.looks or {}
  check(looks["Vintage 01"] and looks["Vintage 01"].UUID == "U1", "a photo's look remembered")
  check(LR.messages[1] and LR.messages[1]:find("b.CR2: no look (Camera Standard)", 1, true), "a photo without a look: " .. tostring(LR.messages[1]))

  local dir = tmp .. "/kit/7-profiles"
  mkdirs(dir)
  local function look(name, amount)
    return string.format(' <crs:Look>\n  <rdf:Description\n     crs:Amount="%s"\n     crs:Name="%s"/>\n </crs:Look>\n', amount, name)
  end
  local steps = {
    { "x__baseline", "", "", "", "" },
    { "x__Look_Vintage01_p50", "Look", "Vintage 01", 'crs:CameraProfile="Adobe Standard"', look("Vintage 01", 0.5) },
    { "x__CameraProfile_CameraStandard", "CameraProfile", "Camera Standard", 'crs:CameraProfile="Camera Standard"', " <crs:Look>\n  <rdf:Description/>\n </crs:Look>\n" },
    { "x__Look_BW01_p100", "Look", "B&W 01", 'crs:CameraProfile="Adobe Standard" crs:ConvertToGrayscale="True"', look("B&amp;W 01", 1) },
  }
  local lines = { "file,source,group,tag,value,extra" }
  for _, st in ipairs(steps) do
    lines[#lines + 1] = table.concat({ st[1] .. ".CR2", "/k/raws/x.CR2", st[2] == "" and "baseline" or "profiles", st[2], st[3], "" }, ",")
    writeFile(dir .. "/" .. st[1] .. ".CR2", "")
    writeFile(dir .. "/" .. st[1] .. ".xmp", '<x:xmpmeta>\n <rdf:Description crs:HasSettings="True" crs:Sharpness="0" '
      .. st[4] .. ">\n" .. st[5] .. " </rdf:Description>\n</x:xmpmeta>\n")
  end
  writeFile(dir .. "/manifest.csv", table.concat(lines, "\n") .. "\n")
  -- Lightroom's own look on a new raw.
  local applyLook = { Name = "Adobe Color", Amount = 1, UUID = "AC" }
  resetLightroom(dir)
  LR.prefs = { looks = looks }
  local realNew = newPhoto
  newPhoto = function(path)
    local p = realNew(path)
    p.settings.CameraProfile, p.settings.Look = "Adobe Standard", applyLook
    return p
  end
  dofile(plugin .. "/RunSession.lua")
  newPhoto = realNew
  local e = LR.exports
  local v = e["x__Look_Vintage01_p50"]
  check(v and v.Look.UUID == "U1" and v.Look.Amount == 0.5 and v.CameraProfile == "Adobe Standard", "a look at an Amount")
  local c = e["x__CameraProfile_CameraStandard"]
  check(c and c.CameraProfile == "Camera Standard" and c.Look.Name == nil, "a camera profile clears the look")
  check(e["x__baseline"] and e["x__baseline"].Look.Name == "Adobe Color", "the baseline keeps Lightroom's look")
  check(e["x__Look_BW01_p100"] == nil, "a look not remembered isn't exported")
  local log = readFile(dir:match("^(.*)/[^/]*$") .. "/lr-out/7-profiles/kit-log.csv") or ""
  check(log:find("x__Look_BW01_p100.CR2,no profile,B&W 01 not remembered", 1, true), "logged: " .. log)
  check(log:find("x__Look_Vintage01_p50.CR2,ok,", 1, true), "the look step is ok: " .. log)
  local raw = LR.photos[dir .. "/x__baseline.CR2"]
  check(raw.settings.Look.Name == "Adobe Color" and raw.settings.CameraProfile == "Adobe Standard", "the raw's look put back")
end

-- Read the Develop sliders ----------------------------------------------------

do
  resetLightroom(tmp)
  local photo = newPhoto(tmp .. "/x.ARW")
  photo.settings.Exposure2012 = 0.5
  LR.target = photo
  LR.savePath = tmp .. "/sliders.csv"
  local ranges = { Exposure2012 = { -5, 5, 0, 0.01 }, Contrast2012 = { -100, 100, 0, 1 }, Temperature = { 2000, 50000, 5200, 50 } }
  mocks.LrDevelopController = {
    getRange = function(n) if ranges[n] then return ranges[n][1], ranges[n][2] end end,
    getValue = function(n) return photo.settings[n] end,
    setValue = function(n, v) photo.settings[n] = v end,
    resetToDefault = function(n) photo.settings[n] = ranges[n][3] end,
    increment = function(n) photo.settings[n] = photo.settings[n] + ranges[n][4] end,
    getProcessVersion = function() return "6.7" end,
  }
  LR.answer = "cancel"
  dofile(plugin .. "/ReadSliders.lua")
  check(#LR.confirms == 1 and LR.confirms[1]:find("x.ARW", 1, true) and LR.confirms[1]:find("Test Catalog.lrcat", 1, true),
    "the sliders command asks first, naming the catalogue and the photo")
  check(photo.settings.Exposure2012 == 0.5 and not io.open(LR.savePath), "cancel moves no slider and writes no table")
  LR.answer = "ok"
  dofile(plugin .. "/ReadSliders.lua")
  -- Written in text mode: CRLF on Windows.
  local csv = (readFile(LR.savePath) or ""):gsub("\r\n", "\n")
  check(csv:find("^# Lightroom test, process version 6.7\n"), "the table's first line")
  check(csv:find("\nExposure2012,-5,5,0,0.01,0.5\n", 1, true), "Exposure's row:\n" .. csv)
  check(csv:find("\nTemperature,2000,50000,5200,50,5200\n", 1, true), "Temperature's row")
  check(not csv:find("Sharpness"), "a setting without a range is left out")
  check(photo.settings.Exposure2012 == 0.5, "each slider put back")
end

rmrf(tmp)
if failures > 0 then
  print(failures .. " failed")
  os.exit(1)
end
print("lightroom plug-in: all passed")

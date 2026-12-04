-- SPDX-License-Identifier: GPL-3.0-or-later
-- File → Plug-in Extras → Remember the selected photos' profiles
--
-- Lightroom takes a profile's look through the SDK only whole, as it holds
-- one itself (name, UUID and parameters); a kit sidecar names the look only.
-- So: pick each profile a kit session uses on some photo by hand (Develop →
-- Profile), select those photos and run this. It keeps each photo's look as
-- Lightroom holds it, by name, for Run a kit session. Nothing is read from
-- Adobe's files: the looks come from Lightroom's own settings of the photos.

local LrApplication = import "LrApplication"
local LrDialogs = import "LrDialogs"
local LrFunctionContext = import "LrFunctionContext"
local LrPathUtils = import "LrPathUtils"
local LrPrefs = import "LrPrefs"

local Kit = require "Kit"

LrFunctionContext.postAsyncTaskWithContext("Ambrotype remember profiles", function(context)
  LrDialogs.attachErrorDialogToFunctionContext(context)
  local catalog = LrApplication.activeCatalog()
  local prefs = LrPrefs.prefsForPlugin()
  local looks = Kit.copy(prefs.looks or {})
  local lines = {}
  for _, photo in ipairs(catalog:getTargetPhotos()) do
    local s = photo:getDevelopSettings()
    local leaf = LrPathUtils.leafName(photo:getRawMetadata("path"))
    if type(s.Look) == "table" and s.Look.Name then
      looks[s.Look.Name] = Kit.copy(s.Look)
      lines[#lines + 1] = string.format("%s: %s (black and white %s)", leaf, s.Look.Name, tostring(s.ConvertToGrayscale))
    else
      lines[#lines + 1] = string.format("%s: no look (%s)", leaf, tostring(s.CameraProfile))
    end
  end
  -- Prefs keep a table only when it is set again as a whole.
  prefs.looks = looks
  local names = {}
  for name in pairs(looks) do
    names[#names + 1] = name
  end
  table.sort(names)
  LrDialogs.message("Profiles remembered", table.concat(lines, "\n") .. "\n\nKnown now: " .. table.concat(names, ", "))
end)

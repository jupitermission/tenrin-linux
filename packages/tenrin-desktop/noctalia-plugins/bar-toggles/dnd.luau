-- Tenrin Do Not Disturb bar toggle widget.
-- Queries Noctalia's DND status and highlights the icon when active.

local active = false

local function render()
  barWidget.setGlyph("bell-off")
  if active then
    barWidget.setGlyphColor("primary")
    barWidget.setTooltip("Do Not Disturb: on")
  else
    barWidget.setGlyphColor("on_surface_variant", "script")
    barWidget.setTooltip("Do Not Disturb: off")
  end
end

local function refresh()
  noctalia.runAsync("noctalia msg notification-dnd-status", function(res)
    if res and res.exitCode == 0 and res.stdout then
      local out = noctalia.string.trim(res.stdout):lower()
      active = (out == "on" or out == "true" or out == "enabled" or string.find(out, "true", 1, true) ~= nil)
      render()
    end
  end)
end

noctalia.setUpdateInterval(2000)
render()

function update()
  refresh()
end

function onClick()
  noctalia.runAsync("noctalia msg notification-dnd-toggle", function()
    refresh()
  end)
end

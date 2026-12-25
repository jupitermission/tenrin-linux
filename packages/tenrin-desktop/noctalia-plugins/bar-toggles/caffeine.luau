-- Tenrin Caffeine bar toggle widget: keeps the screen awake.
-- Noctalia's own cup is as bright off as the clock beside it, so it looks on.
-- Noctalia doesn't say whether Caffeine is on, but the system lists what is
-- keeping it awake.

local ASK = [[systemd-inhibit --list --no-legend --no-pager | grep -qE ' noctalia +idle ']]
local active = false

local function render()
  if active then
    barWidget.setGlyph("caffeine-on")
    barWidget.setGlyphColor("primary")
    barWidget.setTooltip("Caffeine: on (the screen stays awake)")
  else
    barWidget.setGlyph("caffeine-off")
    barWidget.setGlyphColor("on_surface_variant", "script")
    barWidget.setTooltip("Caffeine: off")
  end
end

local function refresh()
  noctalia.runAsync(ASK .. " && echo on || echo off", function(res)
    local now = noctalia.string.trim(res.stdout or "") == "on"
    if now ~= active then
      active = now
      render()
    end
  end)
end

noctalia.setUpdateInterval(2000)
render()
refresh()

function update()
  refresh()
end

function onClick()
  noctalia.runAsync("noctalia msg caffeine-toggle", function()
    refresh()
  end)
end

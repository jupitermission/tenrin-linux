-- Tenrin Sudoless Password bar toggle widget.
-- Manual on/off switch for passwordless sudo via tenrin-sudoless (polkit).

local state_file = "/var/lib/tenrin/sudoless"
local active = false

local function render()
  if active then
    barWidget.setGlyph("shield-off")
    barWidget.setGlyphColor("primary")
    barWidget.setTooltip("Sudoless password: on (click to lock)")
  else
    barWidget.setGlyph("shield-lock")
    barWidget.setGlyphColor("on_surface_variant", "script")
    barWidget.setTooltip("Sudoless password: off (click to unlock)")
  end
end

local function refresh()
  local now = noctalia.fileExists(state_file)
  if now ~= active then
    active = now
    render()
  end
end

noctalia.setUpdateInterval(2000)
active = noctalia.fileExists(state_file)
render()

function update()
  refresh()
end

function onClick()
  noctalia.runAsync("tenrin-sudoless toggle", function()
    refresh()
  end, 60000)
end

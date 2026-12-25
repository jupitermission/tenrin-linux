-- The power menu (Super + Escape). A number does the same as its row.

local list = require("../shared/list.luau")

local function run(command)
  return function()
    panel.close()
    noctalia.runAsync(command)
  end
end

local entries = {
  { key = "1", glyph = "lock", words = "Lock", act = run("tenrin-lock") },
  { key = "2", glyph = "logout", words = "Log out", act = run("tenrin-leave signout") },
  -- The screen locks before it sleeps (config/hypr/hypridle.conf).
  { key = "3", glyph = "moon", words = "Sleep", act = run("systemctl suspend") },
  { key = "4", glyph = "refresh", words = "Restart", act = run("tenrin-leave reboot") },
  { key = "5", glyph = "power", words = "Shut down", act = run("tenrin-leave poweroff") },
}

local function draw()
  local parts = { list.heading("Power"), list.line() }
  for _, entry in entries do
    entry.note = entry.key
    table.insert(parts, list.row(entry))
  end
  return parts
end

function onOpen()
  list.start(draw)
end

function onKey(chord, pressed)
  local entry = entries[tonumber(chord) or 0]
  if entry and pressed then
    entry.act()
  else
    list.key(chord, pressed)
  end
end

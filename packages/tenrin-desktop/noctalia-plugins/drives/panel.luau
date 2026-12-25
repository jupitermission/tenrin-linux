-- The list under the symbol: each drive, what is free on it, Open and Eject.

local list = require("../shared/list.luau")

local drives = {}
local asked = 0

local function amount(bytes)
  if bytes >= 1e12 then
    return string.format("%.1f TB", bytes / 1e12)
  elseif bytes >= 1e9 then
    return string.format("%.0f GB", bytes / 1e9)
  end
  return string.format("%.0f MB", bytes / 1e6)
end

local function open(volume)
  return function()
    noctalia.runAsync({ "xdg-open", volume.mount })
    panel.close()
  end
end

local function eject(drive)
  return function()
    asked += 1
    noctalia.state.set("eject", { path = drive.path, count = asked })
  end
end

local function draw()
  local parts = {}
  local function row(key, glyph, words, note, act)
    table.insert(parts, list.row({ key = key, glyph = glyph, words = words, note = note, act = act }))
  end
  for index, drive in drives do
    if index > 1 then
      table.insert(parts, list.line())
    end
    table.insert(parts, list.heading(drive.name))
    table.insert(parts, list.line())
    for _, volume in drive.volumes do
      if volume.locked then
        row(volume.path, "lock", "Locked: unlock it in Files")
      elseif volume.mount == "" then
        row(volume.path, "folder-off", "Not open")
      else
        row(volume.path, "folder", if #drive.volumes > 1 then `Open {volume.name}` else "Open",
          `{amount(volume.free)} free of {amount(volume.size)}`, if drive.busy then nil else open(volume))
      end
    end
    if #drive.volumes == 0 then
      row(`{drive.path} empty`, "folder-off", "Nothing here Tenrin can open")
    end
    if drive.busy then
      row(`{drive.path} eject`, "loader-2", "Saving. Don't unplug it yet…")
    else
      row(`{drive.path} eject`, "player-eject", "Eject", nil, eject(drive))
    end
  end
  if #parts == 0 then
    row("none", "usb", "No drives plugged in")
  end
  return parts
end

noctalia.state.watch("drives", function(now)
  drives = now or {}
  list.start(draw, list.at())
end)

function onOpen()
  drives = noctalia.state.get("drives") or {}
  list.start(draw)
end

onKey = list.key

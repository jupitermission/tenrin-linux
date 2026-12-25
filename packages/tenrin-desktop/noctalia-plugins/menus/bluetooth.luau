-- Bluetooth: switch it, connect a device, pair a new one, forget one.

local list = require("../shared/list.luau")
local ask = require("./ask.luau")

local bluetooth = {}

local page = nil
local now = nil
local busy = nil
local trouble = nil
local looking = false

local function refresh()
  ask.read({ "bluetooth" }, function(answer)
    now = answer
    if page.open() then
      list.render()
    end
  end)
end

-- Looks for new devices for half a minute, only while the page is open.
local function look()
  if looking then
    return
  end
  looking = true
  local last = 0
  noctalia.runStream("bluetoothctl --timeout 30 scan on; echo finished", function(line)
    if line == "finished" then
      looking = false
      refresh()
    elseif line:find("Device", 1, true) and noctalia.nowMs() - last > 1000 then
      last = noctalia.nowMs()
      if page.open() then
        refresh()
      end
    end
  end)
end

local function change(what, device, waiting)
  return function()
    if busy then
      return
    end
    busy, trouble = { address = device.address, words = waiting }, nil
    list.render()
    ask.change({ `bluetooth-{what}`, device.address }, function(ok, why)
      busy = nil
      if not ok then
        trouble = { address = device.address, why = why }
        if not page.open() then
          noctalia.notifyError(device.name, why)
        end
      end
      refresh()
    end)
  end
end

local function deviceRow(parts, device)
  local note = if busy and busy.address == device.address then busy.words
    elseif device.used then "Connected"
    elseif device.paired then ""
    else "New"
  table.insert(parts, list.row({
    key = device.address,
    glyph = if device.used then "bluetooth-connected" else "bluetooth",
    words = device.name,
    note = note,
    act = if device.used
      then change("leave", device, "Disconnecting…")
      else change("join", device, if device.paired then "Connecting…" else "Pairing…"),
    forget = if device.paired then change("forget", device, "Forgetting…") else nil,
  }))
  if trouble and trouble.address == device.address then
    table.insert(parts, list.hints(trouble.why))
  end
end

function bluetooth.draw()
  local parts = { list.heading("Bluetooth", page.back), list.line() }
  if not now then
    table.insert(parts, list.row({ key = "wait", glyph = "bluetooth", words = "Looking…" }))
    return parts
  end
  if not now.there then
    table.insert(parts, list.row({ key = "none", glyph = "bluetooth-off", words = "No Bluetooth in this computer" }))
    return parts
  end
  table.insert(parts, list.row({
    key = "switch",
    glyph = if now.on then "bluetooth" else "bluetooth-off",
    words = "Bluetooth",
    note = if now.on then "On" else "Off",
    act = function()
      noctalia.runAsync({ "noctalia", "msg", if now.on then "bluetooth-disable" else "bluetooth-enable" }, function()
        refresh()
        look()
      end)
    end,
  }))
  if now.on then
    table.insert(parts, list.line())
    for _, device in now.devices do
      deviceRow(parts, device)
    end
    if looking or #now.devices == 0 then
      table.insert(parts, list.row({
        key = "looking",
        glyph = "search",
        words = if looking then "Looking for devices…" else "Look for devices",
        act = if looking then nil else function()
          look()
          list.render()
        end,
      }))
    end
  end
  table.insert(parts, list.line())
  table.insert(parts, list.row({ key = "more", glyph = "dots", words = "Devices that need a code", act = page.more }))
  table.insert(parts, list.hints("Enter On or off   Del Forget   ⌫ Back"))
  return parts
end

function bluetooth.start(from)
  page = from
  trouble = nil
  refresh()
  look()
end

return bluetooth

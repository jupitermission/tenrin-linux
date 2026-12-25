-- The controls: one row each, with how it is now on the right. Enter switches
-- the simple ones and opens the page for the rest. ← and → turn sound and
-- brightness down and up. Wi-Fi, Bluetooth and sound have pages of their own
-- here, which their symbols on the bar open straight away.

local list = require("../shared/list.luau")

local pages = {
  network = require("./wifi.luau"),
  bluetooth = require("./bluetooth.luau"),
  volume = require("./sound.luau"),
}

local now = {}
local isOpen = false
local page = nil -- the name of the page showing, or nil for the list itself

-- What to ask, all at once: each row fills in as its answer comes, and says
-- nothing until then. One this computer doesn't have stays empty.
local ASK = {
  wifi = "noctalia msg wifi-status",
  network = [[nmcli -t -f NAME,TYPE connection show --active | grep -m1 -E ':(802-11-wireless|802-3-ethernet)$' | sed 's/:[^:]*$//; s/\\:/:/g']],
  bluetooth = "noctalia msg bluetooth-status",
  device = "timeout 2 bluetoothctl devices Connected | head -1 | cut -d' ' -f3-",
  sound = "wpctl get-volume @DEFAULT_AUDIO_SINK@",
  light = "brightnessctl -m -c backlight | head -1 | cut -d, -f4",
  quiet = "noctalia msg notification-dnd-status",
  profile = "powerprofilesctl get",
  battery = [[for b in /sys/class/power_supply/BAT*; do echo "$(cat "$b/capacity")% $(cat "$b/status")"; break; done]],
}

local function ask(names)
  -- Noctalia runs only a few at once, so each queue asks its next when it has
  -- its answer.
  local name = table.remove(names)
  if not name then
    return
  end
  noctalia.runAsync(ASK[name], function(said)
    local value = noctalia.string.trim(said.stdout or "")
    if said.exitCode ~= 0 or value == "" then
      value = nil
    end
    if now[name] ~= value then
      now[name] = value
      if isOpen and not page then
        list.render()
      end
    end
    ask(names)
  end)
end

local function refresh()
  ask({ "device", "quiet", "network" })
  ask({ "profile", "bluetooth", "sound" })
  ask({ "battery", "wifi", "light" })
end

local function run(command)
  return function()
    noctalia.runAsync(command, refresh)
  end
end

-- Noctalia's own page for it.
local function theirs(name)
  return function()
    panel.close()
    noctalia.runAsync({ "noctalia", "msg", "panel-open", "control-center", name })
  end
end

local function turn(name)
  return function(by)
    noctalia.runAsync({ "noctalia", "msg", `{name}-{if by > 0 then "up" else "down"}`, "5" }, refresh)
  end
end

local home, show

-- One of our own pages.
show = function(name)
  return function()
    page = name
    pages[name].start({
      back = home(name),
      more = theirs(name),
      open = function()
        return isOpen and page == name
      end,
    })
    list.start(pages[name].draw)
  end
end

local function onOff(value)
  return if value == nil then nil elseif value == "on" or value == "true" then "On" else "Off"
end

local profiles = {
  ["power-saver"] = "Power saver",
  balanced = "Balanced",
  performance = "Performance",
}

local function draw()
  local parts = { list.heading("Controls"), list.line() }
  local function row(entry)
    table.insert(parts, list.row(entry))
  end

  row({
    key = "network", glyph = "wifi", words = "Network",
    note = now.network or (if now.wifi == nil then nil elseif now.wifi == "off" then "Off" else "Not connected"),
    act = show("network"),
  })
  row({
    key = "bluetooth", glyph = "bluetooth", words = "Bluetooth",
    note = now.device or onOff(now.bluetooth),
    act = show("bluetooth"),
  })
  if now.sound then
    local level = math.round((tonumber(now.sound:match("[%d.]+")) or 0) * 100)
    row({
      key = "volume", glyph = "volume", words = "Sound",
      note = if now.sound:find("MUTED") then "Off" else `{level}%`,
      act = show("volume"), turn = turn("volume"),
    })
  end
  if now.light then
    row({
      key = "brightness", glyph = "sun", words = "Brightness", note = now.light,
      act = theirs("monitor"), turn = turn("brightness"),
    })
  end
  if now.battery and now.battery:match("^%d") then
    local level, state = now.battery:match("^(%S+)%s*(.*)$")
    row({
      key = "battery", glyph = "battery", words = "Battery",
      note = if state == "Charging" then `{level}, charging` else level,
      act = theirs("power"),
    })
  end
  table.insert(parts, list.line())
  row({
    key = "quiet", glyph = "bell-off", words = "Do not disturb", note = onOff(now.quiet),
    act = run("noctalia msg notification-dnd-toggle"),
  })
  local night = noctalia.nightlight.state()
  row({
    key = "night", glyph = "moon", words = "Night light",
    note = if night.force then "On" elseif night.enabled then "At night" else "Off",
    act = function()
      noctalia.nightlight.toggleForce()
    end,
  })
  if now.profile then
    row({
      key = "profile", glyph = "gauge", words = "Power mode", note = profiles[now.profile] or now.profile,
      act = run("noctalia msg power-cycle"),
    })
  end
  table.insert(parts, list.line())
  row({ key = "notifications", glyph = "bell", words = "Notifications", act = theirs("notifications") })
  row({ key = "settings", glyph = "settings", words = "Settings", act = function()
    panel.close()
    noctalia.runAsync("noctalia msg settings-open")
  end })
  row({ key = "power", glyph = "power", words = "Power", act = function()
    noctalia.togglePanel("tenrin/menus:power")
  end })
  return parts
end

-- Back to the list, at the row the page came from.
home = function(key)
  return function()
    page = nil
    list.start(draw, key)
    refresh()
  end
end

noctalia.nightlight.watch(function()
  if isOpen and not page then
    list.render()
  end
end)

function onOpen(context)
  isOpen = true
  if context and pages[context] then
    show(context)()
  else
    home(context)()
  end
end

function onClose()
  isOpen = false
  page = nil
end

function onKey(chord, pressed)
  local own = page and pages[page].key
  if not (own and own(chord, pressed)) then
    list.key(chord, pressed)
  end
end

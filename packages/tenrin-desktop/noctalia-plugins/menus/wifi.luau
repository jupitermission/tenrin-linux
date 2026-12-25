-- Wi-Fi: switch it, join a network, give its password, forget it.

local list = require("../shared/list.luau")
local ask = require("./ask.luau")

local wifi = {}

local page = nil       -- { back, more, open() } from controls.luau
local now = nil        -- what tenrin-controls last said
local busy = nil       -- the network being joined
local trouble = nil    -- { name, why } the last one that failed
local asking = nil     -- the network whose password is being typed
local typed = ""

local function refresh(scan)
  ask.read(if scan then { "wifi", "scan" } else { "wifi" }, function(answer)
    now = answer
    -- Not while someone is typing: the box would lose its place.
    if page.open() and not asking then
      list.render()
    end
  end)
end

local function finish(name)
  return function(ok, why)
    busy = nil
    if ok then
      trouble = nil
    elseif why == "password" then
      -- Wrong, or changed since it was saved.
      trouble = { name = name, why = "That password didn't work." }
      asking = name
    else
      trouble = { name = name, why = why }
    end
    if page.open() then
      list.render()
    elseif not ok then
      noctalia.notifyError(`Couldn't join {name}`, trouble.why)
    end
    refresh()
  end
end

local function join(name, password)
  busy, trouble, asking = name, nil, nil
  list.render()
  if not password then
    ask.change({ "wifi-join", name }, finish(name))
    return
  end
  -- In memory, for this person only, until tenrin-controls has read it.
  local file = `{noctalia.getenv("XDG_RUNTIME_DIR")}/tenrin-wifi-password`
  noctalia.removeFile(file)
  if noctalia.writeFile(file, password .. "\n") then
    ask.change({ "wifi-join", name, file }, finish(name))
  else
    finish(name)(false, "The password couldn't be passed on.")
  end
end

local function send()
  local name, password = asking, typed
  typed = ""
  if name and #password >= 8 then
    join(name, password)
  elseif name then
    trouble = { name = name, why = "A Wi-Fi password has at least 8 characters." }
    list.render()
  end
end

local function choose(network)
  return function()
    if busy then
      return
    elseif network.used then
      ask.change({ "wifi-leave" }, function()
        refresh()
      end)
    elseif network.work then
      page.more()
    elseif network.locked and not network.saved then
      asking, typed, trouble = network.name, "", nil
      list.render()
    else
      join(network.name)
    end
  end
end

local function bars(signal)
  return if signal >= 60 then "wifi" elseif signal >= 35 then "wifi-2" elseif signal >= 15 then "wifi-1" else "wifi-0"
end

local function drawAsking()
  local wrong = trouble and trouble.name == asking
  return {
    list.heading(asking, function()
      asking, typed, trouble = nil, "", nil
      list.render()
    end),
    list.line(),
    ui.column({ gap = 10, paddingH = 15, paddingV = 12 }, {
      ui.label({
        text = if wrong then trouble.why else "Password",
        fontSize = 12,
        color = if wrong then "error" else "on_surface_variant",
      }),
      ui.input({
        key = `password {asking}`,
        password = true,
        focus = true,
        fontSize = 14,
        onChange = function(text)
          typed = text
        end,
        onSubmit = send,
      }),
    }),
    list.line(),
    list.hints("Enter Join   Esc Close"),
  }
end

function wifi.draw()
  if asking then
    return drawAsking()
  end
  local parts = { list.heading("Wi-Fi", page.back), list.line() }
  if not now then
    table.insert(parts, list.row({ key = "wait", glyph = "wifi", words = "Looking…" }))
    return parts
  end
  if not now.there then
    table.insert(parts, list.row({ key = "none", glyph = "wifi-off", words = "No Wi-Fi in this computer" }))
    return parts
  end
  table.insert(parts, list.row({
    key = "switch",
    glyph = if now.on then "wifi" else "wifi-off",
    words = "Wi-Fi",
    note = if now.on then "On" else "Off",
    act = function()
      noctalia.runAsync({ "noctalia", "msg", if now.on then "wifi-disable" else "wifi-enable" }, function()
        refresh(true)
      end)
    end,
  }))
  if now.on then
    table.insert(parts, list.line())
    for _, network in now.networks do
      local note = if busy == network.name then "Joining…"
        elseif network.used then "Connected"
        elseif network.saved then "Saved"
        elseif network.locked then "Password"
        else "Open"
      table.insert(parts, list.row({
        key = `network {network.name}`,
        glyph = bars(network.signal),
        words = network.name,
        note = note,
        act = choose(network),
        forget = if network.saved
          then function()
            ask.change({ "wifi-forget", network.name }, function()
              refresh()
            end)
          end
          else nil,
      }))
      if trouble and trouble.name == network.name then
        table.insert(parts, list.hints(trouble.why))
      end
    end
    if #now.networks == 0 then
      table.insert(parts, list.row({ key = "none", glyph = "wifi-0", words = "No networks in reach" }))
    end
  end
  table.insert(parts, list.line())
  table.insert(parts, list.row({ key = "more", glyph = "dots", words = "Hidden and work networks", act = page.more }))
  table.insert(parts, list.hints("Enter Join or leave   Del Forget   ⌫ Back"))
  return parts
end

function wifi.start(from)
  page = from
  asking, typed, trouble = nil, "", nil
  refresh()
  refresh(true)
end

-- Enter, while the password is being typed.
function wifi.key(chord, pressed)
  if not asking then
    return false
  end
  if chord == "Return" and pressed and typed ~= "" then
    send()
  end
  return true
end

return wifi

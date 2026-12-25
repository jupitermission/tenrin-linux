-- Sound: how loud, where it plays, which microphone, and each app's own level.

local list = require("../shared/list.luau")
local ask = require("./ask.luau")

local sound = {}

local page = nil
local now = nil
local listening = false

local function refresh()
  ask.read({ "sound" }, function(answer)
    now = answer
    if page.open() then
      list.render()
    end
  end)
end

local function run(...)
  noctalia.runAsync({ ... }, refresh)
end

local function level(thing)
  return if thing.off then "Off" else `{thing.level}%`
end

-- `kind` is what pactl calls it: sink, source or sink-input.
local function levelRow(kind, thing, glyph, words)
  return list.row({
    key = `{kind} level {thing.name}`,
    glyph = glyph,
    words = words,
    note = level(thing),
    act = function()
      run("pactl", `set-{kind}-mute`, thing.name, "toggle")
    end,
    turn = function(by)
      -- Never past full, where it only distorts.
      local to = math.clamp((thing.level // 5 + by) * 5, 0, 100)
      thing.level = to
      list.render()
      run("pactl", `set-{kind}-volume`, thing.name, `{to}%`)
    end,
  })
end

local function ends(parts, kind, title, things, glyph, off)
  table.insert(parts, list.heading(title, if kind == "sink" then page.back else nil))
  table.insert(parts, list.line())
  local used = nil
  for _, thing in things do
    if thing.used then
      used = thing
    end
  end
  if used then
    table.insert(parts, levelRow(kind, used, if used.off then off else glyph, "Level"))
  end
  for _, thing in things do
    table.insert(parts, list.row({
      key = `{kind} {thing.name}`,
      glyph = if thing.used then "check" else "point",
      words = thing.words,
      note = if thing.used then "In use" else "",
      act = function()
        run("pactl", `set-default-{kind}`, thing.name)
      end,
    }))
  end
  if #things == 0 then
    table.insert(parts, list.row({ key = `{kind} none`, glyph = off, words = "Nothing connected" }))
  end
end

function sound.draw()
  local parts = {}
  if not now then
    return {
      list.heading("Sound", page.back),
      list.line(),
      list.row({ key = "wait", glyph = "volume", words = "Looking…" }),
    }
  end
  ends(parts, "sink", "Sound", now.outputs, "volume", "volume-off")
  ends(parts, "source", "Microphone", now.inputs, "microphone", "microphone-off")
  if #now.apps > 0 then
    table.insert(parts, list.heading("Apps"))
    table.insert(parts, list.line())
    for _, app in now.apps do
      table.insert(parts, levelRow("sink-input", app, "app-window", app.words))
    end
  end
  table.insert(parts, list.line())
  table.insert(parts, list.hints("← → Level   Enter Choose, mute   ⌫ Back"))
  return parts
end

function sound.start(from)
  page = from
  refresh()
  if not listening then
    listening = true
    -- Says when something changes, and nothing in between.
    noctalia.runStream("LC_ALL=C pactl subscribe", function(line)
      if page.open() and not line:find("client", 1, true) then
        refresh()
      end
    end)
  end
end

return sound

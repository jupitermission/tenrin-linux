-- The parts Tenrin's pop-ups are made of, to Files' measurements: a small
-- heading over a thin line, and 33 px rows with an icon. The row in use has a
-- tint of the accent and a 2 px marker at its edge, and there is only ever one,
-- wherever the keys or the pointer last went.
--
-- A panel gives `draw`, which returns its parts. It passes onKey on to `key`.

local list = {}

local over = nil -- the key of the row in use
local acts = {}  -- the rows that do something, in the order drawn
local draw = nil

function list.render()
  acts = {}
  goBack = nil
  local parts = draw()
  local found = false
  for _, entry in acts do
    found = found or entry.key == over
  end
  if not found and acts[1] then
    over = acts[1].key
    acts = {}
    parts = draw()
  end
  panel.render(ui.column({ gap = 0 }, parts))
end

-- start(draw, key): the panel has just opened, at the row named, or the first.
function list.start(from, key)
  draw = from
  over = key
  list.render()
end

-- at(): the row in use, to stay there when what is shown changes.
function list.at()
  return over
end

-- One row. `act` is what Enter or a click does; without it the row only says
-- something. `turn(by)`, if it has one, is what ← and → do, and `forget` Delete.
function list.row(entry)
  local usable = entry.act ~= nil
  local lit = usable and over == entry.key
  if usable then
    table.insert(acts, entry)
  end
  return ui.row({
    key = entry.key,
    align = "center",
    height = 33,
    fill = if lit then "primary/0.18" else nil,
    onClick = entry.act,
    onHover = if usable
      then function(state)
        if state == "true" and over ~= entry.key then
          over = entry.key
          list.render()
        end
      end
      else nil,
  }, {
    ui.box({ width = 2, height = 33, fill = if lit then "primary" else "primary/0" }),
    ui.row({ flexGrow = 1, align = "center", gap = 10, paddingH = 13 }, {
      ui.glyph({
        name = entry.glyph,
        size = 16,
        color = if lit then "on_surface" else "on_surface_variant",
      }),
      ui.label({
        text = entry.words,
        fontSize = 14,
        maxLines = 1,
        flexGrow = 1,
        color = if usable then "on_surface" else "on_surface_variant",
      }),
      ui.label({ text = entry.note or "", fontSize = 12, maxLines = 1, color = "on_surface_variant" }),
    }),
  })
end

-- `back`, on a page inside another, is what its arrow and Backspace do.
local goBack = nil

function list.heading(text, back)
  goBack = back or goBack
  local parts = {}
  if back then
    table.insert(parts, ui.glyph({ name = "arrow-left", size = 16, color = "on_surface_variant" }))
  end
  table.insert(parts, ui.label({
    text = string.upper(text),
    fontSize = 11,
    maxLines = 1,
    color = "on_surface_variant",
  }))
  return ui.row({ height = 32, align = "center", gap = 10, paddingH = 15, onClick = back }, parts)
end

-- The keys that aren't plain from the rows, along the bottom.
function list.hints(text)
  return ui.row({ height = 32, align = "center", paddingH = 15 }, {
    ui.label({ text = text, fontSize = 11, maxLines = 1, color = "on_surface_variant" }),
  })
end

function list.line()
  return ui.box({ height = 1, fill = "outline_variant" })
end

function list.key(chord, pressed)
  if not pressed then
    return
  end
  if chord == "BackSpace" then
    if goBack then
      goBack()
    end
    return
  end
  if #acts == 0 then
    return
  end
  local at = 1
  for index, entry in acts do
    if entry.key == over then
      at = index
    end
  end
  local entry = acts[at]
  if chord == "Return" then
    entry.act()
  elseif chord == "Delete" then
    if entry.forget then
      entry.forget()
    end
  elseif chord == "Left" or chord == "Right" then
    if entry.turn then
      entry.turn(if chord == "Right" then 1 else -1)
    end
  else
    over = acts[math.clamp(at + (if chord == "Down" then 1 else -1), 1, #acts)].key
    list.render()
  end
end

return list

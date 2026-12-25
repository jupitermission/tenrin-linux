-- The calendar under the clock: one month, today marked, how much of the
-- year has gone, and what is on today if a calendar is set up. ← and → change the month, Enter comes back.

local list = require("../shared/list.luau")

local CELL = 40
local months = 0 -- how many months away from this one

local function label(text, color, bold)
  return ui.label({
    text = text,
    fontSize = 13,
    color = color,
    fontWeight = if bold then "bold" else nil,
  })
end

local function cell(key, text, today, other)
  return ui.row({
    key = key,
    width = CELL,
    height = 33,
    align = "center",
    justify = "center",
    fill = if today then "primary" else nil,
  }, { label(text, if today then "on_primary" elseif other then "on_surface_variant/0.45" else "on_surface", today) })
end

local function arrow(name, by)
  return ui.row({
    width = 28,
    height = 28,
    align = "center",
    justify = "center",
    onClick = function()
      months += by
      render()
    end,
  }, { ui.glyph({ name = name, size = 16, color = "on_surface_variant" }) })
end

-- How much of this year has gone: a bar in the accent, and the figure.
local function year(now)
  local first = os.time({ year = now.year, month = 1, day = 1, hour = 0 })
  local last = os.time({ year = now.year + 1, month = 1, day = 1, hour = 0 })
  local gone = (os.time() - first) / (last - first)
  local width = 7 * CELL - 30
  return ui.column({ gap = 8, paddingH = 15, paddingV = 12 }, {
    ui.row({ align = "center" }, {
      ui.label({ text = tostring(now.year), fontSize = 11, flexGrow = 1, color = "on_surface_variant" }),
      -- Rounded down, so it only says 100% when the year is over.
      ui.label({ text = `{math.floor(gone * 100)}%`, fontSize = 11, color = "on_surface" }),
    }),
    ui.row({ gap = 0, height = 4 }, {
      ui.box({ width = math.round(width * gone), height = 4, fill = "primary" }),
      ui.box({ flexGrow = 1, height = 4, fill = "outline_variant" }),
    }),
  })
end

local function events(now)
  local parts = {}
  local first = os.time({ year = now.year, month = now.month, day = now.day, hour = 0 })
  for _, event in noctalia.calendarEvents() or {} do
    local at = event.startMs // 1000
    if at < first + 86400 and event.endMs // 1000 > first then
      if #parts == 0 then
        table.insert(parts, list.line())
        table.insert(parts, list.heading("Today"))
      end
      table.insert(parts, list.row({
        key = `{event.id} {at}`,
        glyph = "calendar-event",
        words = event.title,
        note = if event.allDay then "All day" else noctalia.formatTime("{:%I:%M%p}", at),
      }))
    end
  end
  return parts
end

function render()
  local now = os.date("*t")
  -- Noon, so a clock change can't move the day.
  local first = os.time({ year = now.year, month = now.month + months, day = 1, hour = 12 })
  local shown = os.date("*t", first)
  -- Weeks start on Monday.
  local before = (shown.wday + 5) % 7

  local parts = {
    ui.row({ height = 32, align = "center", paddingH = 15 }, {
      ui.label({
        text = string.upper(noctalia.formatTime("{:%B %Y}", first)),
        fontSize = 11,
        flexGrow = 1,
        color = "on_surface",
      }),
      arrow("chevron-left", -1),
      arrow("chevron-right", 1),
    }),
    list.line(),
  }

  local names = {}
  for day = 0, 6 do
    -- 5 January 2026 was a Monday.
    local at = os.time({ year = 2026, month = 1, day = 5 + day, hour = 12 })
    table.insert(names, ui.row({ width = CELL, height = 33, align = "center", justify = "center" }, {
      ui.label({ text = noctalia.formatTime("{:%a}", at), fontSize = 12, color = "on_surface_variant" }),
    }))
  end
  table.insert(parts, ui.row({ gap = 0 }, names))

  -- Always six weeks, so the box keeps its size from month to month.
  for week = 0, 5 do
    local days = {}
    for weekday = 0, 6 do
      local at = os.time({
        year = shown.year,
        month = shown.month,
        day = 1 - before + week * 7 + weekday,
        hour = 12,
      })
      local day = os.date("*t", at)
      local today = day.year == now.year and day.yday == now.yday
      table.insert(days, cell(`{week} {weekday}`, tostring(day.day), today, day.month ~= shown.month))
    end
    table.insert(parts, ui.row({ gap = 0 }, days))
  end

  table.insert(parts, list.line())
  table.insert(parts, year(now))

  for _, part in events(now) do
    table.insert(parts, part)
  end
  panel.render(ui.column({ gap = 0 }, parts))
end

function onOpen()
  months = 0
  render()
end

function onKey(chord, pressed)
  if not pressed then
    return
  end
  if chord == "Return" then
    months = 0
  elseif chord == "Left" or chord == "Up" then
    months -= 1
  else
    months += 1
  end
  render()
end

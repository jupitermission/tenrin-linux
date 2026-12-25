-- Tenrin default: how big things are on each screen.
--
-- Each screen starts at the scale Hyprland picks for it. Another, chosen in
-- the display popup or with Super + / and Super + Alt + /, is remembered for
-- that screen in ~/.local/state/tenrin/display-scales, one "screen = 1.6" a
-- line. Take a line out to go back to the automatic one.
--
-- Loaded by keybinds.lua. A hl.monitor() for the same screen in your own
-- custom.lua comes later, so it wins when the desktop starts.

local choices = { 1, 1.25, 1.6, 2, 3, 4 }

local state = (os.getenv("XDG_STATE_HOME") or (os.getenv("HOME") .. "/.local/state")) .. "/tenrin"
local file = state .. "/display-scales"

-- Older apps (X11, through XWayland) are drawn at a whole size, so they stay
-- sharp instead of being stretched.
hl.config({ xwayland = { force_zero_scaling = true } })

local chosen = {}
local saved = io.open(file, "r")
if saved then
    for line in saved:lines() do
        local screen, scale = line:match("^(.-)%s*=%s*([%d.]+)%s*$")
        scale = tonumber(scale)
        if screen and screen ~= "" and scale and scale >= 0.5 and scale <= 8 then chosen[screen] = scale end
    end
    saved:close()
end

-- Written whole, then moved into place, so nothing reads half of it.
local function save()
    local names = {}
    for name in pairs(chosen) do names[#names + 1] = name end
    table.sort(names)
    os.execute("mkdir -p '" .. state:gsub("'", "'\\''") .. "'")
    local out = io.open(file .. ".new", "w")
    if not out then return end
    for _, name in ipairs(names) do out:write(name, " = ", string.format("%.6g", chosen[name]), "\n") end
    out:close()
    os.rename(file .. ".new", file)
end

-- A screen goes by its make and model, so it's known again on another socket;
-- one that doesn't say goes by its socket.
local function known_as(monitor)
    local description = monitor.description
    if description and description ~= "" then return "desc:" .. description end
    return monitor.name
end

-- Hyprland needs a scale that leaves a whole number of pixels each way, in
-- steps of 1/120: the first such from the one asked for upwards.
local function fits(monitor, wanted)
    for step = math.floor(wanted * 120 + 0.5), math.floor(wanted * 120 + 0.5) + 120 do
        if (monitor.width * 120) % step == 0 and (monitor.height * 120) % step == 0 then return step / 120 end
    end
    return wanted
end

tenrin_displays = {}

-- The scale of a screen, by its socket's name ("eDP-1").
function tenrin_displays.set(name, wanted)
    for _, monitor in ipairs(hl.get_monitors()) do
        if monitor.name == name then
            local scale = fits(monitor, wanted)
            chosen[known_as(monitor)] = scale
            hl.monitor({
                output = monitor.name,
                mode = string.format("%dx%d@%.3f", monitor.width, monitor.height, monitor.refresh_rate),
                position = "auto",
                scale = scale,
            })
            save()
            return
        end
    end
end

-- Bigger (1) or smaller (-1) on the screen in use.
function tenrin_displays.step(by)
    for _, monitor in ipairs(hl.get_monitors()) do
        if monitor.focused then
            local next_one
            for _, choice in ipairs(choices) do
                local scale = fits(monitor, choice)
                if by > 0 and scale > monitor.scale + 0.01 then next_one = choice; break end
                if by < 0 and scale < monitor.scale - 0.01 then next_one = choice end
            end
            if next_one then tenrin_displays.set(monitor.name, next_one) end
            return
        end
    end
end

for screen, scale in pairs(chosen) do
    hl.monitor({ output = screen, mode = "preferred", position = "auto", scale = scale })
end

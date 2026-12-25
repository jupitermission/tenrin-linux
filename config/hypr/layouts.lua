-- Tenrin default: scrolling-only workspaces (1-4 persistent on the top bar),
-- column stacking (Super + Shift + L), and keeping floating windows on-screen
-- when monitors change.

local function xy(value) return value.x or value[1], value.y or value[2] end

-- A gap setting as four sides; Hyprland holds it as one number or four.
local function sides(key)
    local gap = hl.get_config(key)
    if type(gap) ~= "table" then
        gap = tonumber(gap) or 0
        return { top = gap, right = gap, bottom = gap, left = gap }
    end
    return {
        top = gap.top or gap[1] or 0, right = gap.right or gap[2] or 0,
        bottom = gap.bottom or gap[3] or 0, left = gap.left or gap[4] or 0,
    }
end

-- Scrolling puts gaps_in at the row's two ends as well as between columns, so
-- subtract it from left/right outer gaps to keep screen edges uniform.
-- Workspaces 1-4 stay persistent so Noctalia's bar always shows 1-4.
local function rule(id)
    local out, between = sides("general.gaps_out"), sides("general.gaps_in")
    out.left = math.max(0, out.left - between.left)
    out.right = math.max(0, out.right - between.right)
    local spec = {
        workspace = tostring(id),
        layout = "scrolling",
        gaps_out = out,
    }
    if id <= 4 then spec.persistent = true end
    hl.workspace_rule(spec)
end

-- Keep the title bar clear of the panel, including on short displays.
local function header()
    return hl.plugin and hl.plugin.hyprbars and 30 or 0
end

-- The part of a display that windows may use: x, y, width and height, less the
-- bar and the gap round the edge.
local function usable(monitor)
    local scale = monitor.scale > 0 and monitor.scale or 1
    local wide, tall = monitor.width / scale, monitor.height / scale
    if monitor.transform % 2 == 1 then wide, tall = tall, wide end
    local kept = type(monitor.reserved) == "table" and monitor.reserved or {}
    local gap = sides("general.gaps_out")
    local left = (kept.left or kept[1] or 0) + gap.left
    local top = (kept.top or kept[2] or 0) + gap.top + header()
    local right = (kept.right or kept[3] or 0) + gap.right
    local bottom = (kept.bottom or kept[4] or 0) + gap.bottom
    return monitor.x + left, monitor.y + top, wide - left - right, tall - top - bottom
end

-- When a display shrinks or goes, Hyprland leaves floating windows where they
-- were, even past the edge. Bring those back, whole; leave the rest alone.
local function bring_back()
    for _, window in ipairs(hl.get_windows() or {}) do
        local workspace, monitor = window.workspace, window.monitor
        local fullscreen = window.fullscreen and window.fullscreen ~= 0
        if window.floating and window.mapped and not fullscreen
            and monitor and workspace and not workspace.special then
            local left, top, wide, tall = usable(monitor)
            local x, y = xy(window.at)
            local w, h = xy(window.size)
            local past = x < monitor.x or y < top
                or x + w > left + wide or y + h > top + tall
            if past then
                local nw, nh = math.min(w, wide), math.min(h, tall)
                local nx = math.max(left, math.min(x, left + wide - nw))
                local ny = math.max(top, math.min(y, top + tall - nh))
                if nw ~= w or nh ~= h then
                    hl.dispatch(hl.dsp.window.resize({
                        x = math.floor(nw), y = math.floor(nh), window = window,
                    }))
                end
                hl.dispatch(hl.dsp.window.move({
                    x = math.floor(nx), y = math.floor(ny), window = window,
                }))
            end
        end
    end
end

hl.on("monitor.layout_changed", bring_back)

tenrin_layouts = {}

-- Keep the pointer where it is while rearranging windows or restoring focus.
local function without_warp(fn)
    local kept = hl.get_config("cursor.no_warps")
    local already = kept == true or kept == 1
    if not already then hl.config({ cursor = { no_warps = true } }) end
    local ok, err = pcall(fn)
    if not already then hl.config({ cursor = { no_warps = false } }) end
    if not ok then error(err, 0) end
end

-- A lone window joins its left neighbour, or its right neighbour at the
-- start of the row. A stacked one goes back out on the side it came from.
local came_from = {}
function tenrin_layouts.stack()
    local ws = hl.get_active_workspace()
    local focused = hl.get_active_window()
    if not ws or ws.id < 1 then return end
    if not focused or focused.floating or not focused.workspace or focused.workspace.id ~= ws.id then return end
    local x = xy(focused.at)
    local left, right, sharing, tiled = {}, false, 0, 0
    for _, window in ipairs(hl.get_workspace_windows(tostring(ws.id)) or {}) do
        if window.mapped and not window.floating then
            local other = xy(window.at)
            tiled = tiled + 1
            if math.abs(other - x) < 2 then
                sharing = sharing + 1
            elseif other < x then
                left[#left + 1] = { window = window, x = other }
            else
                right = true
            end
        end
    end
    if tiled < 2 then return end
    table.sort(left, function(a, b) return a.x > b.x end)
    local direction
    local beside
    if sharing > 1 then
        direction = came_from[focused.address] or "next"
        came_from[focused.address] = nil
    else
        direction = left[1] and "prev" or "next"
        came_from[focused.address] = left[1] and "next" or "prev"
        for _, other in ipairs(left) do
            if not beside and left[1].x - other.x >= 2 then beside = other.window end
        end
    end
    without_warp(function()
        hl.dispatch(hl.dsp.layout("consume_or_expel " .. direction))
        if beside and not right then hl.dispatch(hl.dsp.focus({ window = beside })) end
        hl.dispatch(hl.dsp.focus({ window = focused }))
    end)
end

function tenrin_layouts.current() return "scrolling" end

local function rules()
    for id = 1, 10 do rule(id) end
end
rules()
-- Again once custom.lua has been read, in case it changes the gaps.
hl.on("hyprland.start", rules)
hl.on("config.reloaded", rules)

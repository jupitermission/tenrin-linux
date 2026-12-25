-- Tenrin default: window rules, as decided; add your own in
-- ~/.config/hypr/custom.lua.

-- Noctalia animates its own surfaces; keep Hyprland animations off them so
-- panels and bars never tear when opening or closing, and blur their glass.
hl.layer_rule({
    name = "tenrin-noctalia-no-anim",
    match = { namespace = "^noctalia-(bar-.+|notification|dock|panel|attached-panel|osd|window-switcher)$" },
    no_anim = true,
})
hl.layer_rule({
    name = "tenrin-noctalia-blur",
    match = { namespace = "^noctalia-(bar-.+|notification|dock|panel|attached-panel|osd|window-switcher)$" },
    blur = true,
    blur_popups = true,
    ignore_alpha = 0.5,
})

-- Subtle 95% frosted translucency on dark UI apps (terminals, Flea, Radio).
-- Write uses 98% opacity for comfortable long-form reading and writing.
-- Browser, video, images, PDFs, Satty and office apps stay solid.
hl.window_rule({
    name = "tenrin-frosted-windows",
    match = { class = "^(foot|tenrin\\.(about|keybinds|menu|network|btop)|com\\.thisisgm\\.flea(\\.picker)?|tenrin-radio)$" },
    opacity = "0.95 0.95",
})
hl.window_rule({
    name = "tenrin-write-opacity",
    match = { class = "^tenrin-write$" },
    opacity = "0.98 0.98",
})

-- Satty screenshot annotator: floating, centred, no animation, solid opacity
-- so screenshot colours stay accurate.
hl.window_rule({
    name = "tenrin-satty",
    match = { class = "^com\\.gabm\\.satty$" },
    float = true,
    center = true,
    no_anim = true,
    max_size = { "monitor_w*0.92", "monitor_h*0.92" },
})

-- Tenrin Command Bar: draggable floating square card (replaces a traditional
-- menu), 95% frosted blur, 1 px active accent border, no extra title bar. It
-- closes when it loses the keyboard, which follows the pointer, so it keeps it
-- while it's open: moving the pointer off it doesn't close it.
hl.window_rule({
    name = "tenrin-commandbar",
    match = { class = "^tenrin-commandbar$" },
    float = true,
    center = true,
    size = "640 550",
    max_size = { "monitor_w*0.95", "monitor_h*0.9" },
    opacity = "0.95 0.95",
    stay_focused = true,
})

-- Apps may not maximise themselves: the tiling layout decides sizes.
hl.window_rule({
    name = "tenrin-suppress-maximize",
    match = { class = ".*" },
    suppress_event = "maximize",
})

-- Older X11 apps (through XWayland) open invisible helper windows while
-- dragging; don't let them take focus.
hl.window_rule({
    name = "tenrin-fix-xwayland-drags",
    match = {
        class = "^$",
        title = "^$",
        xwayland = true,
        float = true,
        fullscreen = false,
        pin = false,
    },
    no_focus = true,
})

-- About (tenrin-about) floats in the middle, at the size it asks for, but
-- never bigger than the screen: on a small screen it shrinks and redraws to
-- fit, rather than hanging off the edge with the logo cut away.
hl.window_rule({
    name = "tenrin-about",
    match = { class = "^tenrin\\.about$" },
    float = true,
    center = true,
    max_size = { "monitor_w*0.95", "monitor_h*0.95" },
})

-- Keyboard shortcuts (Super + K) float in the middle, never bigger than the
-- screen.
hl.window_rule({
    name = "tenrin-keybinds",
    match = { class = "^tenrin\\.keybinds$" },
    float = true,
    center = true,
    max_size = { "monitor_w*0.95", "monitor_h*0.95" },
})

-- Which windows float: small, short-lived ones,
-- in the middle and never bigger than the screen. Everything else, PDFs
-- included, takes a place in the layout.
--
-- At 875 x 600: opening and saving files (Flea's file picker, and GTK's
-- behind it), the menu's terminal windows and NetworkManager's password
-- prompt, btop and Bitwarden.
hl.window_rule({
    name = "tenrin-dialogs",
    match = { class = "^(com\\.thisisgm\\.flea\\.picker|xdg-desktop-portal-gtk|tenrin\\.(menu|network|btop)|Bitwarden)$" },
    float = true,
    center = true,
    size = "875 600",
    max_size = { "monitor_w*0.95", "monitor_h*0.9" },
})
hl.window_rule({
    name = "tenrin-file-choosers",
    match = { title = "^(Open a file|Open File|Open Files|Open Folder|Save File|Save As|Select File|Select Folder|File Upload)$" },
    float = true,
    center = true,
    size = "875 600",
    max_size = { "monitor_w*0.95", "monitor_h*0.9" },
})

-- At 1100 x 700: LocalSend.
hl.window_rule({
    name = "tenrin-localsend",
    match = { class = "^org\\.localsend\\.localsend_app$" },
    float = true,
    center = true,
    size = "1100 700",
    max_size = { "monitor_w*0.95", "monitor_h*0.9" },
})

-- At their own size: the calculator and the image viewer (About is above).
hl.window_rule({
    name = "tenrin-own-size",
    match = { class = "^(org\\.gnome\\.Calculator|imv)$" },
    float = true,
    center = true,
    max_size = { "monitor_w*0.95", "monitor_h*0.9" },
})

-- Bitwarden never shows in a screen share or recording.
hl.window_rule({
    name = "tenrin-bitwarden-private",
    match = { class = "^Bitwarden$" },
    no_screen_share = true,
})

-- Picture in picture: 600 x 338 at the top right,
-- 40 in from the edges, no border, on top on every workspace.
hl.window_rule({
    name = "tenrin-picture-in-picture",
    match = { title = "^(Picture-in-Picture|Picture in picture)$" },
    float = true,
    pin = true,
    size = "600 338",
    move = "monitor_w-window_w-40 40",
    border_size = 0,
})

-- The recording preview stays in the corner as the workspace changes.
hl.window_rule({
    name = "tenrin-camera",
    match = { class = "^tenrin\\.camera$" },
    float = true,
    pin = true,
    no_focus = true,
    size = "320 180",
    move = "monitor_w-window_w-40 monitor_h-window_h-40",
})

-- Google Meet's own small window, which Chromium names after the meeting
-- ("Meet - ..."), not "Picture in picture": the same, at the bottom right.
hl.window_rule({
    name = "tenrin-meet-picture-in-picture",
    match = { class = "^chromium$", title = "^Meet - .+" },
    float = true,
    pin = true,
    size = "600 338",
    keep_aspect_ratio = true,
    move = "monitor_w-window_w-40 monitor_h-window_h-40",
    border_size = 0,
})

-- A popped-out window (Super + O, below) has its corners rounded by 8, the
-- one exception to square corners: it shows it's
-- out of the layout.
hl.window_rule({
    name = "tenrin-popped-out",
    match = { tag = "tenrin-popped" },
    rounding = 8,
})

-- Games: while any window is full screen the
-- computer doesn't lock or sleep by itself; Steam's games open full screen,
-- and Steam's own window takes its place in the layout like any other.
hl.window_rule({
    name = "tenrin-fullscreen-stays-awake",
    match = { class = ".*" },
    idle_inhibit = "fullscreen",
})
hl.window_rule({
    name = "tenrin-steam-games",
    match = { class = "^steam_app_[0-9]+$" },
    fullscreen = true,
})

-- And while a window is full screen on a display you can see (a game,
-- usually), the touchpad keeps working while keys are held, and the pointer
-- hides after 2 seconds still. Otherwise both are back as usual: the
-- touchpad rests while you type, and the pointer stays.
-- A maximised window doesn't count.
local function game_settings()
    local playing = false
    for _, ws in ipairs(hl.get_workspaces()) do
        if ws.visible and ws.has_fullscreen and ws.fullscreen_mode ~= 1 then playing = true end
    end
    hl.config({
        input = { touchpad = { disable_while_typing = not playing } },
        cursor = { inactive_timeout = playing and 2 or 0 },
    })
end
hl.on("window.fullscreen", game_settings)
hl.on("workspace.active", game_settings)
hl.on("window.close", game_settings)
hl.on("config.reloaded", game_settings)

-- Super + O: pops the window you're using out to the middle at 1300 x 900, on
-- top on every workspace; again puts it back as it was. On a screen smaller
-- than that it hangs over the edges (decided). `hyprctl eval
-- 'tenrin_pop_out()'` does the same.
local popped = {} -- address -> whether it floated before
local function has_tag(window, name)
    local tags = window.tags or ""
    if type(tags) == "string" then return tags:find(name, 1, true) ~= nil end
    for _, t in pairs(tags) do
        if tostring(t):find(name, 1, true) then return true end
    end
    return false
end
function tenrin_pop_out()
    local window = hl.get_active_window()
    if not window then return end
    local w = "address:" .. window.address
    if has_tag(window, "tenrin-popped") then
        hl.dispatch(hl.dsp.window.pin({ action = "disable", window = w }))
        hl.dispatch(hl.dsp.window.tag({ tag = "-tenrin-popped", window = w }))
        if not popped[window.address] then
            hl.dispatch(hl.dsp.window.float({ action = "disable", window = w }))
        end
        popped[window.address] = nil
    else
        popped[window.address] = window.floating
        hl.dispatch(hl.dsp.window.float({ action = "enable", window = w }))
        hl.dispatch(hl.dsp.window.resize({ x = 1300, y = 900, window = w }))
        hl.dispatch(hl.dsp.window.center({ window = w }))
        hl.dispatch(hl.dsp.window.pin({ action = "enable", window = w }))
        hl.dispatch(hl.dsp.window.tag({ tag = "+tenrin-popped", window = w }))
    end
end

-- A compositor decoration stays with its own window as windows overlap.
-- Never load a binary built for a different Hyprland, including the interval
-- between a rolling update and the next sign-in. Keep the desktop usable
-- without a header if the matching build is still to come.
function tenrin_headers(colors)
    if not hl.plugin then return end
    -- Hyprland reaps children itself. A successful pipe can still report
    -- "No child processes" on close, so read the comparison's own answer.
    local check = io.popen(
        'test /proc/$PPID/exe -ef /usr/bin/Hyprland && '
        .. 'pacman -Q tenrin-hyprland | cmp -s - /usr/lib/tenrin/hyprland-version && echo match')
    if not check then return end
    local matches = check:read("l") == "match"
    check:close()
    if not matches then return end

    -- Declare the plugin every time the config is read. Its namespace is
    -- available on the pass after Hyprland loads the shared library.
    hl.plugin.load("/usr/lib/tenrin/hyprbars.so")
    local bars = hl.plugin.hyprbars
    if not bars then return end

    -- This rule follows the window when it changes between floating and
    -- tiled, even on a workspace whose other windows stay tiled.
    hl.window_rule({
        name = "tenrin-no-tiled-header",
        match = { float = false },
        ["hyprbars:no_bar"] = true,
    })
    -- None on apps that draw their own title bar, or there would be two: Flea
    -- (and its file picker), GNOME's apps, Pinta and Chromium. Not its web
    -- apps (chrome-...): they have no bar of their own, so they need this one.
    -- Each rule names floating: without it, Hyprland drops the rule when a
    -- window that opened tiled is floated, and the second bar comes back.
    hl.window_rule({
        name = "tenrin-own-header",
        match = {
            float = true,
            class = "^(com\\.thisisgm\\.flea(\\.picker)?|xdg-desktop-portal-gtk|org\\.gnome\\..+|com\\.github\\.PintaProject\\.Pinta|chromium|tenrin-commandbar|com\\.gabm\\.satty)$",
        },
        ["hyprbars:no_bar"] = true,
    })
    -- Nor on picture in picture, which has no frame at all.
    hl.window_rule({
        name = "tenrin-picture-in-picture-no-header",
        match = { float = true, title = "^(Picture-in-Picture|Picture in picture)$" },
        ["hyprbars:no_bar"] = true,
    })
    -- The title of the window in use stands out; the others' step back.
    hl.window_rule({
        name = "tenrin-header-not-in-use",
        match = { float = true, focus = false },
        ["hyprbars:title_color"] = colors.secondary,
    })
    local maximise = [[hyprctl dispatch 'hl.dsp.window.fullscreen({ mode = "maximized", action = "toggle" })']]
    hl.config({ plugin = { hyprbars = {
        bar_height = 30, bar_color = colors.raised, bar_blur = false,
        -- The window's edge goes round the header too.
        bar_part_of_window = true, bar_precedence_over_border = true,
        bar_text_font = "JetBrains Mono",
        bar_text_size = 12, ["col.text"] = colors.foreground,
        on_double_click = maximise,
    } } })
    -- Inter draws × two thirds the size of □ (6 px to 9), so it's asked for
    -- at half as big again, and the two match.
    local function button(icon, size, action)
        bars.add_button({
            bg_color = colors.raised, fg_color = colors.foreground,
            size = size, icon = icon, action = action,
        })
    end
    button("×", 30, [[hyprctl dispatch 'hl.dsp.window.close()']])
    button("□", 20, maximise)
end

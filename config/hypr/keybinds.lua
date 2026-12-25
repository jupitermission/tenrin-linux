-- Tenrin default: keybindings.
-- Add or change bindings in ~/.config/hypr/custom.lua.
-- Every binding has a description, so `hyprctl binds` and
-- `tenrin keybinds` can list them in plain words.

local function bind(keys, description, action, opts)
    opts = opts or {}
    opts.description = description
    hl.bind(keys, action, opts)
end

-- Scrolling workspace rules and column stacking (Super + Shift + L).
dofile((os.getenv("XDG_DATA_HOME") or (os.getenv("HOME") .. "/.local/share"))
    .. "/tenrin/defaults/hypr/layouts.lua")
-- How big things are on each screen, remembered (displays.lua).
dofile((os.getenv("XDG_DATA_HOME") or (os.getenv("HOME") .. "/.local/share"))
    .. "/tenrin/defaults/hypr/displays.lua")

-- Command Bar (replaces traditional desktop menu) and Noctalia shell panels.
bind("SUPER + SPACE", "Command Bar", hl.dsp.exec_cmd("tenrin-commandbar toggle"))
bind("SUPER + ALT + SPACE", "Shell settings", hl.dsp.exec_cmd("noctalia msg settings-toggle"))
bind("SUPER + ESCAPE", "Session menu", hl.dsp.exec_cmd("noctalia msg panel-toggle tenrin/menus:power"))

bind("SUPER + ALT + MINUS", "Smaller camera", hl.dsp.window.resize({ window = "class:tenrin.camera", x = -64, y = -36, relative = true }))
bind("SUPER + ALT + EQUAL", "Larger camera", hl.dsp.window.resize({ window = "class:tenrin.camera", x = 64, y = 36, relative = true }))

local controls = "noctalia msg panel-toggle control-center "
local ours = "noctalia msg panel-toggle tenrin/menus:controls "
bind("SUPER + CTRL + A", "Sound", hl.dsp.exec_cmd(ours .. "volume"))
bind("SUPER + CTRL + B", "Bluetooth", hl.dsp.exec_cmd(ours .. "bluetooth"))
bind("SUPER + CTRL + N", "Network", hl.dsp.exec_cmd(ours .. "network"))
bind("SUPER + CTRL + D", "Display", hl.dsp.exec_cmd(controls .. "monitor"))
bind("SUPER + CTRL + R", "Calendar", hl.dsp.exec_cmd("noctalia msg panel-toggle tenrin/menus:calendar"))
bind("SUPER + CTRL + P", "Battery and power", hl.dsp.exec_cmd(controls .. "power"))

-- Everything on the screen in use, a size bigger or smaller.
bind("SUPER + SLASH", "Make everything bigger", function() tenrin_displays.step(1) end)
bind("SUPER + ALT + SLASH", "Make everything smaller", function() tenrin_displays.step(-1) end)

-- Notifications (Noctalia).
bind("SUPER + COMMA", "Newest notification", hl.dsp.exec_cmd("noctalia msg notification-invoke-latest"))
bind("SUPER + SHIFT + COMMA", "Dismiss all notifications", hl.dsp.exec_cmd("noctalia msg notification-clear-active"))
bind("SUPER + SHIFT + ALT + COMMA", "Notification list", hl.dsp.exec_cmd(controls .. "notifications"))
bind("SUPER + CTRL + ALT + COMMA", "Do not disturb", hl.dsp.exec_cmd("noctalia msg notification-dnd-toggle"))

-- Lock screen (Noctalia ext-session-lock-v1).
bind("SUPER + CTRL + L", "Lock now", hl.dsp.exec_cmd("tenrin-lock"))

-- Apps: each opens the default app for that job.
bind("SUPER + RETURN", "Terminal", hl.dsp.exec_cmd("foot"))
bind("SUPER + SHIFT + B", "Web browser", hl.dsp.exec_cmd("chromium"))
bind("SUPER + SHIFT + F", "Files", hl.dsp.exec_cmd("flea --gui"))
bind("SUPER + SHIFT + E", "Editor", hl.dsp.exec_cmd("foot nvim"))
bind("SUPER + SHIFT + W", "Write", hl.dsp.exec_cmd("tenrin-write"))

-- Keyboard shortcuts list in a floating terminal.
bind("SUPER + K", "Keyboard shortcuts", hl.dsp.exec_cmd("foot --app-id=tenrin.keybinds sh -c 'tenrin keybinds | less -R'"))

-- Windows
bind("SUPER + W", "Close window", hl.dsp.window.close())
bind("SUPER + F", "Full screen", hl.dsp.window.fullscreen({ mode = "fullscreen" }))
bind("SUPER + T", "Toggle floating or tiled", hl.dsp.window.float({ action = "toggle" }))
bind("SUPER + O", "Pop out, on top everywhere; again puts it back", function() tenrin_pop_out() end)
-- Super + M tucks the window away, out of sight on the special workspace
-- "tucked"; its app's icon in the dock brings it back.
bind("SUPER + M", "Tuck the window away", hl.dsp.window.move({ workspace = "special:tucked", follow = false }))

local directions = { LEFT = "l", RIGHT = "r", UP = "u", DOWN = "d" }
for key, dir in pairs(directions) do
    local word = key:lower()
    bind("SUPER + " .. key, "Focus " .. word, hl.dsp.focus({ direction = dir }))
    bind("SUPER + SHIFT + " .. key, "Swap window " .. word, hl.dsp.window.swap({ direction = dir }))
    bind("SUPER + SHIFT + CTRL + " .. key, "Move window to the monitor " .. word,
        hl.dsp.window.move({ monitor = dir }))
    bind("SUPER + SHIFT + ALT + " .. key, "Move workspace to the monitor " .. word,
        hl.dsp.workspace.move({ monitor = dir }))
end

bind("SUPER + MINUS", "Make narrower", hl.dsp.window.resize({ x = -100, y = 0, relative = true }),
    { repeating = true })
bind("SUPER + EQUAL", "Make wider", hl.dsp.window.resize({ x = 100, y = 0, relative = true }),
    { repeating = true })
bind("SUPER + mouse:272", "Move window", hl.dsp.window.drag(), { mouse = true })
bind("SUPER + mouse:273", "Resize window", hl.dsp.window.resize(), { mouse = true })

-- Workspaces (scrolling-only; Super + Shift + L stacks/unstacks columns)
bind("SUPER + SHIFT + L", "Stack or unstack", function() tenrin_layouts.stack() end)
for i = 1, 10 do
    local key = tostring(i % 10) -- workspace 10 is on the 0 key
    bind("SUPER + " .. key, "Go to workspace " .. i, hl.dsp.focus({ workspace = i }))
    bind("SUPER + SHIFT + " .. key, "Move window to workspace " .. i,
        hl.dsp.window.move({ workspace = i }))
end
bind("SUPER + TAB", "Next workspace", hl.dsp.focus({ workspace = "e+1" }))
bind("SUPER + SHIFT + TAB", "Previous workspace", hl.dsp.focus({ workspace = "e-1" }))
bind("SUPER + mouse_down", "Next workspace", hl.dsp.focus({ workspace = "e+1" }))
bind("SUPER + mouse_up", "Previous workspace", hl.dsp.focus({ workspace = "e-1" }))

-- Clipboard: Super + C / V / X / A work in every app, as Cmd does on a Mac.
-- Hyprland sends the app's own shortcut instead. Terminals use
-- Ctrl + Shift + C and V, because Ctrl + C there stops the running program.
-- The key goes down, then up 50 ms later: a single send_shortcut can leave
-- the key stuck (https://github.com/hyprwm/Hyprland/discussions/14099).
local function send(mods, key)
    hl.dispatch(hl.dsp.send_key_state({ mods = mods, key = key, state = "down" }))
    hl.timer(function()
        hl.dispatch(hl.dsp.send_key_state({ mods = mods, key = key, state = "up" }))
    end, { timeout = 50, type = "oneshot" })
end

local function in_terminal()
    local window = hl.get_active_window()
    return window ~= nil and window.class == "foot"
end

local function shortcut(key, terminal_too)
    return function()
        if terminal_too and in_terminal() then
            send("CTRL SHIFT", key)
        else
            send("CTRL", key)
        end
    end
end

bind("SUPER + C", "Copy", shortcut("C", true))
bind("SUPER + V", "Paste", shortcut("V", true))
bind("SUPER + CTRL + V", "Clipboard history", hl.dsp.exec_cmd("noctalia msg panel-toggle clipboard"))
bind("SUPER + X", "Cut", shortcut("X", false))
bind("SUPER + A", "Select all", shortcut("A", false))

-- Wallpapers: your own (Pictures/Wallpapers), and Wallhaven's.
bind("SUPER + CTRL + W", "Choose a wallpaper", hl.dsp.exec_cmd("noctalia msg panel-toggle wallpaper"))
bind("SUPER + SHIFT + P", "Browse Wallhaven", hl.dsp.exec_cmd("noctalia msg panel-toggle noctalia/wallhaven:browser"))

-- Capture: screenshots (grim + slurp + satty), screen recording
-- (gpu-screen-recorder) and colour picker (hyprpicker).
bind("Print", "Screenshot area", hl.dsp.exec_cmd("tenrin-screenshot area"))
bind("SHIFT + Print", "Screenshot window", hl.dsp.exec_cmd("tenrin-screenshot window"))
bind("CTRL + Print", "Screenshot screen", hl.dsp.exec_cmd("tenrin-screenshot screen"))
bind("SUPER + Print", "Quick screenshot to clipboard", hl.dsp.exec_cmd("tenrin-screenshot quick"))
bind("ALT + Print", "Screen recording", hl.dsp.exec_cmd("tenrin-record toggle desktop"))
bind("CTRL + ALT + Print", "Screen recording with mic", hl.dsp.exec_cmd("tenrin-record toggle mic"))
bind("SUPER + SHIFT + C", "Colour picker", hl.dsp.exec_cmd("tenrin-screenshot color"))

-- Hardware keys. They work on the lock screen too (locked). Noctalia handles
-- volume and brightness changes along with their on-screen displays.
local function key(keys, description, command, repeating)
    bind(keys, description, hl.dsp.exec_cmd(command), { locked = true, repeating = repeating })
end
-- The computer's own power button: apps are asked to close first. systemd leaves
-- the button to this while the desktop runs (tenrin-power-button, autostart.lua).
key("XF86PowerOff", "Shut down", "tenrin-leave poweroff", false)
key("XF86AudioRaiseVolume", "Volume up", "noctalia msg volume-up 5", true)
key("XF86AudioLowerVolume", "Volume down", "noctalia msg volume-down 5", true)
key("XF86AudioMute", "Mute", "noctalia msg volume-mute", false)
key("XF86AudioMicMute", "Microphone mute", "noctalia msg mic-mute", false)
key("XF86MonBrightnessUp", "Brightness up", "noctalia msg brightness-up", true)
key("XF86MonBrightnessDown", "Brightness down", "noctalia msg brightness-down", true)
key("XF86AudioPlay", "Play or pause", "playerctl play-pause", false)
key("XF86AudioPause", "Play or pause", "playerctl play-pause", false)
key("XF86AudioNext", "Next track", "playerctl next", false)
key("XF86AudioPrev", "Previous track", "playerctl previous", false)

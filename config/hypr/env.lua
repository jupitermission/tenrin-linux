-- Tenrin default: environment variables for the session.
-- Only variables every computer needs. Graphics-card ones are never set here:
-- they come from tenrin-gpu-detect, at the end of this file.

local home = os.getenv("HOME")
local data = os.getenv("XDG_DATA_HOME") or (home .. "/.local/share")

-- Cursor size, for apps that read either variable.
hl.env("XCURSOR_SIZE", "24")
hl.env("HYPRCURSOR_SIZE", "24")

-- Qt apps: use Wayland, fall back to X11 (through XWayland) if they can't,
-- and follow Noctalia's active palette via qt6ct.
hl.env("QT_QPA_PLATFORM", "wayland;xcb")
hl.env("QT_QPA_PLATFORMTHEME", "qt6ct")

-- Chromium and Electron apps: run on Wayland when it's there, for sharp text
-- with fractional scaling.
hl.env("ELECTRON_OZONE_PLATFORM_HINT", "auto")

-- Starship uses terminal ANSI colours, so one config follows every theme.
-- To use your own prompt, set this again in custom.lua.
hl.env("STARSHIP_CONFIG", data .. "/tenrin/defaults/starship/starship.toml")

-- nmtui, the text network menu, and other menus drawn the same way: the
-- terminal's own background and text, with the chosen line in the accent
-- colour. They're terminal colours, so they follow every theme.
hl.env("NEWT_COLORS", table.concat({
    "root=default,default", "roottext=default,default", "window=default,default",
    "border=blue,default", "shadow=default,default", "title=blue,default",
    "label=default,default", "textbox=default,default", "acttextbox=black,blue",
    "listbox=default,default", "actlistbox=black,blue",
    "sellistbox=blue,default", "actsellistbox=black,blue",
    "button=black,blue", "actbutton=black,blue", "compactbutton=default,default",
    "checkbox=default,default", "actcheckbox=black,blue",
    "entry=default,default", "disentry=gray,default", "helpline=default,default",
    "emptyscale=default,gray", "fullscale=default,blue",
}, " "))

-- Graphics-card settings. tenrin-gpu-detect looks at this computer's graphics
-- chips each time Hyprland loads its settings and prints only what they need
-- (nothing for Intel, AMD or a virtual machine; a few settings for NVIDIA),
-- with "# ok" as its last line. They're applied only when that line arrives,
-- so a run that failed sets nothing. Your own custom.lua loads after this and
-- can change any of them. The same settings, with their reasons, are in
-- ~/.local/state/tenrin/gpu.env.
local run = io.popen("tenrin-gpu-detect --env 2>/dev/null")
if run then
    local printed = run:read("*a") or ""
    run:close()
    if printed:match("# ok\n?$") then
        for line in printed:gmatch("[^\n]+") do
            local name, value = line:match("^([%a_][%w_]*)=(.*)$")
            if name then
                hl.env(name, value)
            end
        end
    end
end

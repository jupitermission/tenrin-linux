-- The live session's Hyprland settings, copied to the live user's
-- ~/.config/hypr/custom.lua. Only the stick has them.

-- The keyboard layout chosen in the installer, kept across reloads until restart.
local keyboard = io.open("/run/tenrin-live/keyboard.lua", "r")
if keyboard then
    keyboard:close()
    dofile("/run/tenrin-live/keyboard.lua")
end

-- Once the desktop is up: say so (session.sh waits for it), then open the
-- installer over it. Closing the installer leaves the desktop to try.
hl.on("hyprland.start", function()
    hl.exec_cmd("touch /run/tenrin-live/desktop-ready; exec /usr/lib/tenrin-live/installer.sh")
end)

hl.window_rule({
    name = "tenrin-live-installer",
    match = { class = "^tenrin\\.installer$" },
    fullscreen = true,
})

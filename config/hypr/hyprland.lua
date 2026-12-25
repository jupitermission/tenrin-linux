-- ~/.config/hypr/hyprland.lua: the main Hyprland config for Tenrin Linux.
--
-- Written once by tenrin-setup-user, only if missing, and never rewritten.
-- It does nothing but load the layers in order, so later ones win:
--   1. Tenrin's defaults  ~/.local/share/tenrin/defaults/hypr/*.lua
--   2. active theme       ~/.local/share/tenrin/current/theme/hyprland.lua
--   3. your own changes   ~/.config/hypr/custom.lua
-- Put your changes in custom.lua: updates and theme switches never touch it.
-- Delete this file and run tenrin-setup-user to get a fresh copy.

local home = os.getenv("HOME")
local data = os.getenv("XDG_DATA_HOME") or (home .. "/.local/share")
local config = os.getenv("XDG_CONFIG_HOME") or (home .. "/.config")

-- Load a file if it exists. A missing file is skipped rather than stopping
-- Hyprland, so a half-set-up account still gets a working desktop.
local function load(path)
    local f = io.open(path, "r")
    if f then
        f:close()
        dofile(path)
    end
end

local defaults = data .. "/tenrin/defaults/hypr/"
for _, name in ipairs({ "env", "input", "looknfeel", "keybinds", "windowrules", "autostart" }) do
    load(defaults .. name .. ".lua")
end

load(data .. "/tenrin/current/theme/hyprland.lua")

load(config .. "/hypr/custom.lua")

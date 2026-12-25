-- ~/.config/nvim/init.lua: the main Neovim config for Tenrin Linux.
--
-- Written once by tenrin-setup-user, only if missing, and never rewritten.
-- It loads, in order: Tenrin's defaults, the active theme colours, then
-- your own lua/custom.lua (in this folder) if it exists.

local data = vim.env.XDG_DATA_HOME or (vim.env.HOME .. "/.local/share")
local defaults = data .. "/tenrin/defaults/nvim/defaults.lua"

if vim.uv.fs_stat(defaults) then
  dofile(defaults)
end

pcall(require, "custom")

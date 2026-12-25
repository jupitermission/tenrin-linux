-- Tenrin default: Neovim, set up as LazyVim. Loaded by ~/.config/nvim/init.lua.
--
-- What it does, in order:
--   1. fetches lazy.nvim (the plugin manager) the first time, at the exact
--      version Tenrin tested, listed in lazy-lock.json beside this file;
--   2. starts LazyVim, then Tenrin's few changes (lua/tenrin/plugins/), then
--      your own plugin files in ~/.config/nvim/lua/plugins/;
--   3. colours everything with the `tenrin` scheme that Noctalia's template
--      writes, and repaints when the theme changes, while Neovim is open.
-- Your own settings go in ~/.config/nvim/lua/custom.lua, loaded after this.

local data = vim.env.XDG_DATA_HOME or (vim.env.HOME .. "/.local/share")
local here = data .. "/tenrin/defaults/nvim"
local theme = data .. "/tenrin/current/theme/nvim"
local lockfile = here .. "/lazy-lock.json"
local manager = vim.fn.stdpath("data") .. "/lazy/lazy.nvim"

-- Show Tenrin's colours even if the plugins can't load (no network yet).
local function plain_colours()
  vim.opt.runtimepath:prepend(theme)
  pcall(vim.cmd.colorscheme, "tenrin")
end

-- The commit Tenrin pinned lazy.nvim to, or nil if the list can't be read.
local function pinned_commit()
  local file = io.open(lockfile, "r")
  if not file then
    return nil
  end
  local ok, pins = pcall(vim.json.decode, file:read("*a"))
  file:close()
  return ok and type(pins) == "table" and pins["lazy.nvim"] and pins["lazy.nvim"].commit or nil
end

if not vim.uv.fs_stat(manager) then
  local commit = pinned_commit()
  local cloned = vim.system({ "git", "clone", "--quiet", "--filter=blob:none",
    "https://github.com/folke/lazy.nvim.git", manager }):wait()
  if cloned.code == 0 and commit then
    cloned = vim.system({ "git", "-C", manager, "checkout", "--quiet", commit }):wait()
  end
  if cloned.code ~= 0 then
    vim.fn.delete(manager, "rf")
    plain_colours()
    vim.notify("Tenrin: couldn't download Neovim's plugins (are you online?). "
      .. "Neovim works without them; restart it once you're connected.", vim.log.levels.WARN)
    return
  end
end
vim.opt.runtimepath:prepend(manager)

local spec = {
  { "LazyVim/LazyVim", import = "lazyvim.plugins" },
  { import = "tenrin.plugins" },
}
-- Your own plugin files, if you've made the folder.
if vim.uv.fs_stat(vim.fn.stdpath("config") .. "/lua/plugins") then
  table.insert(spec, { import = "plugins" })
end

require("lazy").setup({
  spec = spec,
  lockfile = lockfile,
  defaults = { lazy = false, version = false },
  install = { colorscheme = { "tenrin" } },
  -- Updates come with Tenrin's, at versions it has tested: no checks here.
  checker = { enabled = false },
  change_detection = { notify = false },
  -- lazy.nvim trims the runtime path; keep Tenrin's folders on it.
  performance = { rtp = { paths = { here, theme } } },
})

-- Repaint when Noctalia writes a new tenrin.lua. It replaces the
-- file in one go, so watch its folder, and wait a moment for the rest.
local watcher = vim.uv.new_fs_event()
local pending = false
if watcher and vim.uv.fs_stat(theme .. "/colors") then
  watcher:start(theme .. "/colors", {}, function(_, name)
    if name ~= "tenrin.lua" or pending then
      return
    end
    pending = true
    vim.defer_fn(function()
      pending = false
      if vim.g.colors_name == "tenrin" then
        pcall(vim.cmd.colorscheme, "tenrin")
      end
    end, 100)
  end)
end

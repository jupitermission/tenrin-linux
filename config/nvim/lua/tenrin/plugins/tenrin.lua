-- Tenrin's changes to LazyVim. Keep this list short: LazyVim is used as it is.
-- To undo one, set it back in a file of your own in ~/.config/nvim/lua/plugins/.
return {
  {
    "LazyVim/LazyVim",
    opts = {
      -- Tenrin's active theme colours, written by Noctalia's template.
      colorscheme = "tenrin",
      -- No "what's new" window after updates; Tenrin's release notes say it.
      news = { lazyvim = false, neovim = false },
    },
  },
  {
    -- Tenrin has no animation where you work: the page jumps rather than
    -- glides, and indent guides and the rest appear at once.
    "folke/snacks.nvim",
    init = function()
      vim.g.snacks_animate = false
    end,
    opts = { scroll = { enabled = false } },
  },
}

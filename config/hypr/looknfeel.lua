-- Tenrin default: gaps, 1 px accent border, sharp corners, selective blur,
-- scrolling-only workspaces, and no animation.
-- Colours live in the file Noctalia's theme template writes, never here.

hl.config({
    general = {
        -- 10 px everywhere: Hyprland puts gaps_in on each window's side, so 5
        -- makes 10 between two windows.
        gaps_in = 5,
        gaps_out = 10,
        -- Crisp 1 px active accent border, quiet muted edge on inactive windows.
        border_size = 1,
        resize_on_border = true,
        -- Easier to catch a window's edge to resize it, and the pointer
        -- shows a resize arrow there, so you can see you've caught it.
        extend_border_grab_area = 8,
        hover_icon_on_border = true,
        -- Scrolling-only desktop across every workspace.
        layout = "scrolling",
    },
    decoration = {
        -- Sharp square corners everywhere. Global opacity stays 1.0 so browser,
        -- video, images, PDFs and office apps stay solid; windowrules.lua
        -- applies 0.95 frosted translucency selectively to terminals, Flea,
        -- Command Bar and Tenrin apps.
        rounding = 0,
        active_opacity = 1.0,
        inactive_opacity = 1.0,
        blur = {
            enabled = true,
            xray = false,
            size = 6,
            passes = 2,
            vibrancy = 0.1696,
        },
        shadow = {
            enabled = false,
        },
    },
    -- No animation where you work: windows and workspaces change at once.
    -- To turn animations on, override this in ~/.config/hypr/custom.lua.
    animations = {
        enabled = false,
    },
    scrolling = {
        -- Two windows fit side by side; one alone fills the screen.
        column_width = 0.5,
        fullscreen_on_one_column = true,
        -- The row slides only as far as it must to show the focused window.
        focus_fit_method = 1,
        follow_focus = true,
    },
    misc = {
        disable_hyprland_logo = true,
        force_default_wallpaper = 0,
        disable_splash_rendering = true,
        allow_session_lock_restore = true,
        focus_on_activate = true,
    },
})

-- Starting up: the start-up picture stays until Tenrin's cover is over it, and
-- no pointer shows before then. Only Tenrin's own Hyprland has these two
-- settings; any other starts without them.
if hl.get_config("misc.startup_hold_layer") ~= nil then
    hl.config({ misc = { startup_hold_layer = "overlay:tenrin.cover" } })
end
if hl.get_config("cursor.hide_at_startup") ~= nil then
    hl.config({ cursor = { hide_at_startup = true } })
end

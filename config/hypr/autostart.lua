-- Tenrin default: programs started with the session.

hl.on("hyprland.start", function()
    -- First, the start-up cover: it holds the still name and tagline over the
    -- desktop until the bar and wallpaper are there, then fades cleanly out.
    hl.exec_cmd("/usr/lib/tenrin/tenrin-cover desktop")

    -- The power button is the desktop's (keybinds.lua) for as long as it runs.
    hl.exec_cmd("/usr/lib/tenrin/tenrin-power-button")

    -- Hand the session's environment to systemd and D-Bus, so apps started
    -- by them (file pickers, portals, Noctalia) see the same settings as the
    -- desktop. Then start Noctalia (bar, notifications, controls, idle
    -- timers and wallpaper), Hypridle (locks before sleep), keep Tenrin Command Bar warm in the background for
    -- instant Super + Space / emblem toggle, record clipboard history via
    -- tenrin clipboard (skipping password managers), and signal tenrin-cover
    -- once the bar and wallpaper are drawn. Then, if this start is from a restore
    -- point, ask whether to keep it.
    hl.exec_cmd(
        "dbus-update-activation-environment --systemd --all; "
        .. "noctalia --daemon; "
        .. "tenrin-commandbar --daemon & "
        .. "hypridle --quiet --config \"${XDG_DATA_HOME:-$HOME/.local/share}/tenrin/defaults/hypr/hypridle.conf\" & "
        .. "wl-paste --type text --watch tenrin clipboard store >/dev/null 2>&1 & "
        .. "wl-paste --type image/png --watch tenrin clipboard store --picture >/dev/null 2>&1 & "
        .. "(/usr/lib/tenrin/tenrin-desktop-drawn; "
        .. "[ ! -x /usr/lib/tenrin/tenrin-restore-prompt ] || /usr/lib/tenrin/tenrin-restore-prompt) &"
    )
end)

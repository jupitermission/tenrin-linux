-- Tenrin default: keyboard, mouse and touchpad.

hl.config({
    input = {
        -- The installer (M7) writes the user's own layout; US until then.
        kb_layout = "us",
        follow_mouse = 1,
        sensitivity = 0,
        touchpad = {
            -- Content follows the fingers, as on a phone or a Mac.
            natural_scroll = true,
            disable_while_typing = true,
            -- Two-finger click for a right click, anywhere on the pad.
            clickfinger_behavior = true,
            tap_to_click = true,
        },
    },
})

-- The keybindings list (Super + K) runs a shortcut by pressing its keys with
-- wtype, whose own keyboard has its keys in other places than a real one. So
-- for that keyboard alone, shortcuts go by the key's name, not its place.
hl.device({
    name = "hl-virtual-keyboard-wtype",
    resolve_binds_by_sym = true,
})

-- Three fingers left or right: the next or previous workspace.
hl.gesture({
    fingers = 3,
    direction = "horizontal",
    action = "workspace",
})

-- Dragging a window that fills its space lifts it out where you hold it, rather
-- than jumping its middle to the pointer; a click that barely moves lifts nothing.
hl.config({ binds = { drag_center_window = false, drag_threshold = 6 } })

-- The pointer only moves when you move it. Opening the Command Bar, or changing
-- window with the keyboard, leaves it where it was. To have it follow the
-- window you switch to, put this in ~/.config/hypr/custom.lua:
--   hl.config({ cursor = { no_warps = false } })
hl.config({ cursor = { no_warps = true } })

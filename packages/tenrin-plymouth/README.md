# tenrin-plymouth

Tenrin's own start-up and shutdown screens. The package name is the old placeholder; the screens are Tenrin's programs, not Plymouth.

It has the **single start-up and disk password program**, the **desktop fade**, the **sign-in screen** and the **shutdown screen**.

## One program from password to desktop

`tenrin-unlock` starts in the start-up files (initramfs) and stays alive right across `switch-root` until Hyprland takes the display, so nothing changes hands on the way.

- Opens every connected display directly through `libdrm` in its preferred mode (the exact mode Hyprland chooses by default), falling back to `/dev/fb0` if no KMS card is ready yet.
- Draws the still orange name and white "Linux Computer System" tagline **first**, before opening keyboards, so the picture hits the screen straight away.
- When systemd asks for the disk password (`/run/systemd/ask-password`), one box and one line appear under the name. After Enter, keyboards are released and the still name and tagline stay on screen across `switch-root` with no gap, no text and no animation.
- When the kernel swaps `simpledrm` for the real graphics driver, `tenrin-unlock` moves onto the real card and redraws the still name there.
- Right before Hyprland starts, `tenrin-start-desktop` calls `tenrin-unlock --handoff` over `/run/tenrin/splash.sock`. `tenrin-unlock` closes each active framebuffer with `DRM_IOCTL_MODE_CLOSEFB` (keeping the picture lit on every CRTC), drops DRM master, leaves `/dev/tty0` in graphics mode, and exits.
- `tenrin-start-desktop` sets `AQ_SPLASH_ADOPT=1`, so `tenrin-aquamarine` adopts that lit frame with no modeset and no blink, and `tenrin-hyprland` holds its first frames back (`misc:startup_hold_layer`) until `tenrin-cover desktop` puts the same still picture above the desktop.
- Once the bar and wallpaper are drawn (`tenrin-desktop-drawn`), `tenrin-cover desktop` fades smoothly into the desktop over 300 ms (or clears at once with Reduce motion).

Sizes match the lock screen: 400 wide for both the name and the box, scaled 1.2× above 140 dots an inch and 1.5× above 200, read from the display's EDID (`scale_for` and `places_on` in `start-up.h`).

- What is typed before the box appears is kept for it
- Tab shows or hides the password, and hides it again after 15 seconds
- Shift+Tab switches layout when more than one layout is set; the layout is named only then
- Caps Lock is named only when it can be read
- A wrong password keeps the cursor and says so; so does a password that could not be handed to systemd
- If graphics fail, the keyboard cannot be taken for this screen alone, this program crashes, or the kernel line has `tenrin.unlock=text`, the plain-text prompt still unlocks
- It goes after 40 seconds (50 over the desktop) whatever has happened, and at once if the user switches VT, another password is asked for, or start-up stops on an error

The password is never logged, never written to disk, and is wiped after it is handed over. While the password box is up it grabs keyboards for itself, so the text console behind it does not keep a copy of the keys. Crash dumps are off for this program.

- An accent typed with two keys becomes one letter (´ then e is é), from the same table the desktop's apps use. Nothing shows until the second key; Backspace or Esc forgets the first. Without the table, keys type what they did before
- There is nothing to click, so there is no pointer: Enter unlocks
- A long password moves along inside the box, so its end is always in sight

The installer still refuses passwords that need two-key accents, because the plain-text prompt can't type them all. Known gap: Portuguese apps make ç from ´ then c, and this screen makes ć; the ç key works.

`make check` tests the accents on every layout the installer offers, DRM mode selection, the handoff socket, and screen layout at twelve sizes; `./test-unlock FOLDER` keeps the pictures.

Undo: leave this package out, or add `tenrin.unlock=text` to the kernel line. The text prompt remains.

## The sign-in screen

The disk's password leads straight to the desktop, so this is only for after signing out, or if the desktop stops. It looks and works like the disk's: both draw and read keys with `password.h`, and only the words differ.

greetd runs `tenrin-signin` (in `tenrin-desktop`) as its own user, `greeter`, which has no rights but the screen and the keyboards. That runs `tenrin-signin-screen`, which hands the password to greetd (`greetd.h`). greetd checks it and starts the desktop.

- After too many wrong passwords the account is locked for a while, and the line says for how long
- Ctrl+Alt+F2 and the rest still go to another text screen. The keyboard is given back first, and what was typed is wiped
- If the screen can't be drawn, the keyboard can't be taken, this program crashes, or greetd asks for more than a password, the question comes in plain text instead (`agreety`)
- It is for one person: whoever `/etc/tenrin/signin-user` names. Anyone else can sign in through the plain text
- Known gap: the screen stays on for as long as nobody signs in

Undo: `sudo touch /etc/tenrin/signin-text` for the plain text. `make check` tries it against a pretend greetd.

## The shutdown screen

The outlined emblem alone, 160 across in the middle, until the power goes. Two steps draw the same picture:

1. `tenrin-cover leave poweroff`, `reboot` or `firmware`, run by the Tenrin menu. It fades the desktop out over 300 ms (at once with Reduce motion), then asks systemd to do the work
2. `tenrin-cover leaving` (`tenrin-leave@.service`), started by the shutdown itself. It draws on the bare screen once the desktop has gone. The power button and `systemctl poweroff` get this step without the fade

- The program that asks systemd is separate from the one that draws. Shutting down waits at most 1.5 seconds for the fade, and goes ahead if the picture fails
- If the shutdown is refused, the desktop comes back at once. Tenrin then asks again in the open, in case it only needs the admin password, and says so if that fails too
- After 15 seconds the picture goes whatever has happened, and the console says that it is taking longer than usual, so a stuck shutdown is never hidden
- Keys and clicks stop at the picture, so nothing is typed into a window that can't be seen
- The shutdown screen takes the display over before the desktop is told to end: it moves to a console of its own (`/dev/tty63`), draws there, and `tenrin-leave-hold` keeps the desktop and its session until it has. A desktop that ends first turns the display off, which blinked black for about 0.1 s. The order is Omarchy's, without Plymouth. It is given 1.5 s; after that the desktop ends anyway
- If its pictures are missing or damaged, the old start-up picture can show instead. The computer still shuts down
- `tenrin-cover` itself does not check for unsaved work: `tenrin-leave` does, below

Undo: replace `tenrin-leave` with `systemctl poweroff` and `systemctl reboot` in `packages/tenrin-desktop/noctalia-plugins/menus/power.luau` and `packages/tenrin-commandbar/source/providers.cpp`, and mask `tenrin-leave@poweroff.service` and `tenrin-leave@reboot.service`.

## Signing out and in

`tenrin-leave`, which every button for signing out, restarting and shutting down runs, asks each window to close. If one stays, to ask about unsaved work say, it stops there and says so; choosing the same again within a minute goes ahead. So does the computer's power button while the desktop runs (`tenrin-power-button`); at the sign-in screen, or if the desktop stops, it shuts down at once. `systemctl` doesn't ask. Signing out, then:

- `tenrin-cover leave signout` fades the desktop into the still name
- `tenrin-between@signout.service` takes the screen over with the same picture, on `/dev/tty63`, before the desktop ends. After 15 seconds with no sign-in screen it goes back to the first console
- the sign-in screen draws its box under the name and comes to the front
- once signed in, `tenrin-between@signin.service` keeps the still name up, and the desktop fades cleanly out of it as it does when starting up

The desktop and the sign-in screen may start those two services without a password (`50-tenrin-between.rules`). They only draw. Without them signing out and in still works, with moments of black.

## Why not stock Plymouth?

Stock Arch Plymouth (`26.134.222-3`, spinner theme) was tested on a copy of an installed Tenrin disk in the VM with two keyboard layouts configured (British first).

It could:

- ask for the disk password and unlock, then reach sign-in
- name the active layout (`English (UK)`)
- show Caps Lock
- fall back to a plain-text prompt (Esc, and `plymouth.enable=0`)

It could not:

- hide and show the password: typing only added dots; Tab did nothing
- switch keyboard layout: Alt+Shift, Shift+Tab and the other tries left `English (UK)` on screen

The stock spinner also draws Arch's logo, which Tenrin must not ship.

# Lucide icons

Tenrin's interface icons come from [Lucide](https://lucide.dev), an open-source icon set (ISC licence; some icons MIT, from Feather). The files here are Lucide's own, unchanged, from release 1.91.0 (`lucide-icons-1.91.0.zip`, sha256 `533deedc372b9b0da1c1b44254793597be2e8cee5091a1cf4710db7718aac8a1`). `LICENSE` is Lucide's licence, kept with them as it asks.

Each icon draws in `currentColor`; Tenrin's apps give it the colour for its role when they show it (`packages/tenrin-ui/qml/Icon.qml`). Only the icons Tenrin uses are kept here; add one by copying it from the same release, unchanged.

| File | Lucide name | Used for |
| --- | --- | --- |
| `circle-exclamation-point.svg` | circle-exclamation-point (alias circle-alert) | the error symbol (Search, the lock screen) |
| `lock.svg` | lock | the password field (the lock screen) |
| `bluetooth.svg`, `bluetooth-connected.svg`, `bluetooth-off.svg` | the same names | Bluetooth on the bar: on, a device connected, off |
| `wifi.svg`, `wifi-low.svg`, `wifi-zero.svg`, `wifi-off.svg` | the same names | Wi-Fi on the bar: strong, weaker, weakest or connecting, off or offline |
| `ethernet-port.svg` | ethernet-port | a wired connection on the bar |
| `volume.svg`, `volume-1.svg`, `volume-2.svg`, `volume-x.svg` | the same names | sound on the bar: silent, low, loud, muted |
| `battery.svg`, `battery-low.svg`, `battery-medium.svg`, `battery-full.svg`, `battery-charging.svg` | the same names | the battery on the bar, by level, and charging |
| `x.svg` | x | closing a notification |
| `sun.svg` | sun | brightness, in the on-screen display |
| `clipboard-list.svg` | clipboard-list | clipboard history |
| `alarm-clock.svg` | alarm-clock | reminders, on the bar, in the menu and their popup |
| `bell.svg`, `bell-dot.svg`, `bell-off.svg` | the same names | the notification list on the bar: nothing waiting, some waiting, do not disturb |
| `monitor.svg` | monitor | the display icon on the bar, and its popup |
| `mic.svg`, `mic-off.svg` | the same names | the microphone on and muted, in the on-screen display |
| `calendar.svg` | calendar | the clock's popup |
| `chevron-left.svg`, `chevron-right.svg` | the same names | the previous and next month in the clock's popup |
| `layout-grid.svg` | layout-grid | All apps, in the dock |
| `app-window.svg` | app-window | An app in the dock with no icon of its own |
| `coffee.svg`, `sun-moon.svg`, `circle-dot.svg`, `refresh-cw.svg` | the same names | keep awake, night light, recording and updates |
| `memory-stick.svg` | memory-stick | optional memory readout on the bar |
| `bot.svg`, `plus.svg`, `terminal.svg`, `puzzle.svg`, `gamepad-2.svg` | the same names | AI agents on the bar and in its popup (icon, add `+`, sessions, Make tiles) |
| `book-open.svg`, `contrast.svg`, `copy-check.svg`, `cpu.svg`, `droplet.svg`, `file-cog.svg`, `image.svg`, `info.svg`, `keyboard.svg`, `layout-dashboard.svg`, `log-out.svg`, `moon.svg`, `network.svg`, `package-minus.svg`, `package-plus.svg`, `palette.svg`, `power.svg`, `printer.svg`, `rotate-ccw.svg`, `rotate-ccw-clock.svg`, `settings.svg`, `stethoscope.svg`, `stretch-horizontal.svg`, `webcam.svg`, `wrench.svg` | the same names | the Tenrin menu’s sections and entries |
| `house.svg`, `folder.svg`, `folder-open.svg`, `folder-plus.svg`, `download.svg`, `headphones.svg`, `film.svg`, `trash.svg`, `usb.svg`, `hard-drive.svg`, `search.svg`, `arrow-left.svg`, `arrow-up.svg`, `list.svg`, `triangle-exclamation-point.svg`, `circle-check.svg` | the same names | Files and the file picker: places, drives, the path bar, views and states |
| `radio.svg` | radio | a station in Radio's list |
| `file.svg`, `file-text.svg`, `file-image.svg`, `file-music.svg`, `file-video-camera.svg`, `file-archive.svg`, `file-spreadsheet.svg`, `file-code.svg`, `file-terminal.svg`, `file-box.svg` | the same names | Files: the kind of each file |

# tenrin-ui

The design kit Tenrin's own apps share, so they look like one family. A static QML module, `import Tenrin.UI`, built into each app, so every app stays a single binary. Made with the first app, Radio, on 2026-12-15; it grows with each app after it. Not a package of its own.

- **`Look`** (C++, a singleton): the active theme's colour tokens written by Noctalia (`~/.local/share/tenrin/current/theme/tenrin-ui.json`, falling back to the Matte Black theme's defaults), the UI (`JetBrains Mono`) and prose (`Inter`) font families, the type sizes, and the appearance settings in `~/.local/state/tenrin/appearance` (`text_size`, `reduce_motion`), both watched so a change shows at once. Roles: `field`, `surfaceLow`, `window`, `raised`, `selection`, `foreground`, `secondary`, `boundary`, `focus`, `error`, `success`, `warning`, `link`, `inUse`, `textSelection`, `textSelectionText`, and `accents`.
- **`Label`**: text in `Look.uiFont` (`JetBrains Mono`) at Tenrin's scale (`kind`: meta, label, body, subheading, heading), wrapping rather than cut off, with figures that line up.
- **`KeyHint`**: a key and what it does, for the row of hints along the bottom, or a key on its own beside what it changes (`name` then says what it does, for screen readers); also a button, at least 24 × 24 px, so nothing is keyboard-only.
- **`FooterBar`**: shared bottom chrome bar (`surfaceLow`, 1 px top hairline) with subtle mono status on the bottom-left and clickable `KeyHint` items anchored bottom-right, matching Flea's footer.
- **`Icon`**: a Lucide icon, its file unchanged (from `assets/icons/lucide/`), in a role's colour.
- **`TextField`**: a one-line text box with its label above, on the raised surface with a 1 px edge and a 2 px focus ring; Tab moves on. `echoMode` for a password, `select` and `selectAll`, and `cancelled` on Esc.
- **`ListRow`**: a row as Search draws them: 33 px high, with a tint of the accent and a 2 px marker where you are, white words, raised on hover, a 2 px focus ring when the list has the keyboard. Dense lists set `minimumHeight` and `verticalPadding`; lists where several rows can be chosen set `ring` to the keyboard's row. `clickedWith(modifiers)`, `doubleClicked` and `contextMenu(x, y)` for Ctrl and Shift clicks, opening and the right button. A `pointer` shared by the rows, with `pointed`, gives the list one highlight that follows the keys or the pointer, whichever moved last.
- **`PointerMoves`**: tells a pointer that moved from one a list scrolled beneath, for that one highlight.
- **`WindowMover`**: put first in a bar, it lets the bar move the window: press anywhere that isn't a button and drag. `FooterBar` has one already.
- **`FileRow`**: one file in a list, on `ListRow`: its icon or its picture, its name (wrapping), then columns of details; `compact` puts the details under the name for a narrow window, `dimmed` for what can't be picked. Made with Files, 2026-12-17, like the parts below.
- **`FileTile`**: one file in a grid: a 120 × 75 picture or a 48 px icon, the name under it on up to three lines.
- **`PathBar`**: Back and Up, the path as parts you can click (shortened from the left with "…" when too long), then the window's own tools; `editing` swaps the parts for a text box to type a path in.
- **`IconButton`**: a 32 px toolbar button with one Lucide icon; `on` marks the one in use. Its name and key are for screen readers and the tooltip.
- **`KeyButton`**: a button that shows its key first ("Esc Cancel"), `plain`, `primary` (what Enter does) or `danger` (a 2 px error edge and error words, for what can't be undone).
- **`Menu`**: a menu drawn inside the window, each entry with its key on the right; entries can lead to another menu, be tick boxes, separators or unavailable. ↑ ↓, Enter or →, ← or Esc, Space.
- **`DialogCard`**: a question or short task drawn inside the window over what it's about, never a separate popup: a title (with an optional icon), a line or two, then its tick boxes, text box and buttons.
- **`CheckBox`**: a tick box and its words; checked is filled in the active accent colour with a tick.
- **`PortalFilePicker`**: open and save through xdg-desktop-portal `FileChooser` (never `QFileDialog` / `QtQuick.Dialogs`), so the desktop's Files picker always appears. `openFile(title, nameFilters, folder?)`, `saveFile(title, nameFilters, suggestedName, folder?)`; `accepted(url)`, `rejected`, `failed(message)`, and `busy` while the dialog is up. Name filters use Qt's shape (`"Markdown files (*.md)"`).

`Look.icon` keeps each icon it has drawn, by name and colour, so a long list doesn't redraw the same one for every row.

An app adds it in its `CMakeLists.txt` with `add_subdirectory(<repo>/packages/tenrin-ui tenrin-ui)` and links `tenrin-uiplugin`; its `main.cpp` has `Q_IMPORT_QML_PLUGIN(Tenrin_UIPlugin)`. See `packages/tenrin-radio/` for an example. When an app needs a part the kit doesn't have, add it here rather than in the app.

# tenrin-commandbar

**Command Bar**, Tenrin's floating launcher and quick-action bar. Built in C++20 and Qt Quick on the shared design kit [`tenrin-ui`](../tenrin-ui/) as a single binary, `/usr/bin/tenrin-commandbar`.

- **What it handles:** launching apps, running desktop and session commands, finding files, calculating maths, converting units, currencies and time zones, small developer helpers and inserting emojis or symbols (with `wtype` / `wl-clipboard` as optional dependencies).
- **Fast toggle:** runs quietly in the background (`tenrin-commandbar --daemon`) and listens on a local socket so `tenrin-commandbar toggle` opens or hides the window straight away.
- **Commands:**
  - `tenrin-commandbar` — open the Command Bar
  - `tenrin-commandbar --daemon` — start silently in the background
  - `tenrin-commandbar toggle` — toggle the window open or closed
  - `tenrin-commandbar show [QUERY]` — open the window, optionally pre-filled
  - `tenrin-commandbar hide` — hide the window
  - `tenrin-commandbar query [--json] TEXT` — run a query headlessly and print matches
- **Checks:** `tenrin-commandbar-check` (run in `PKGBUILD`'s `check()`) tests fuzzy matching, maths, conversions, developer helpers, emojis and providers offline with no display server.

Build by hand:

```sh
cmake -S packages/tenrin-commandbar -B build -G Ninja
cmake --build build
build/tenrin-commandbar-check
```

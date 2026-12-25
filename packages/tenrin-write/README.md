# tenrin-write

**Write**, Tenrin's quiet Markdown editor: one page, no permanent formatting toolbar. Built in C++20 and Qt Quick on the shared design kit [`tenrin-ui`](../tenrin-ui/) as a single binary, `tenrin-write`.

## What works today

- Opens plain UTF-8 Markdown files, renders supported formatting live, and saves only when you ask.
- Typing a heading marker (`# `) or list marker, or closing bold, italic or strikethrough markers, formats live as you write. Inline-code handling is still early.
- Pastes plain text only. Selection formatting lives under **Actions** (`Ctrl + /`); find is `Ctrl + F`; `Super + Shift + W` opens a new document.
- Works completely offline and follows Tenrin's active theme and text size. Markdown files open in Write by default.

## Protecting your files

Qt's rich-text document model can alter or drop some Markdown syntax, so Write is deliberately cautious:

- When opening a file, Write compares the original bytes against its re-serialised Markdown. If anything would change, you must save to a new file — Write refuses to overwrite the original.
- Unchanged files are never rewritten, and saving under a new name will not overwrite an existing file.
- Before saving, Write re-checks the file on disk against the bytes it opened and replaces it atomically with `QSaveFile`. (This does not lock files against simultaneous edits by other programs.)
- Current limits: 8 MiB maximum file size; local and remote images are disabled; raw HTML is not rendered. Use copies while Write is in development.
- After an edit, a private recovery draft is written after 800 ms of inactivity to `$XDG_STATE_HOME/tenrin/write/recovery` (`~/.local/state/tenrin/write/recovery` by default). You can open a recovery draft as a new untitled document from **Actions**. This is crash recovery, not autosave: a normal save or confirmed discard deletes the draft, while drafts left by a crash stay until you remove them.

## Build and test

Build in a clean Arch container or VM rather than on a computer you rely on. With Qt 6.8+, Qt Quick, CMake and Ninja:

```sh
cmake -S packages/tenrin-write -B build-write -G Ninja
cmake --build build-write
ctest --test-dir build-write --output-on-failure
```

Try a throwaway file inside the development VM:

```sh
work="$(mktemp -d)"
printf '# A quiet page\n\nA **Markdown** document.\n' > "$work/example.md"
build-write/tenrin-write "$work/example.md"
```

For packaging, `bash packages/tenrin-write/make-source.sh` creates a source archive from the committed branch.

## What's left

See the [roadmap](../../docs/ROADMAP.md) for the planned Rust rewrite and upcoming features (task lists, tables, links, local images, spellchecking, find-and-replace, export, outline and `tenrin` CLI integration).

Until those land, keep testing on copies — especially around heading/list continuation, undo boundaries, screen-reader labels across text sizes, external-edit handling and crash-draft recovery.

## Design references

Typora, Omawrite and MarkText served as interaction references. Write uses no source code or artwork from them.

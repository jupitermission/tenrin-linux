# Write

A quiet page for Markdown. Native C++20 and Qt Quick, using the existing
`tenrin-ui` kit, with one editor and no permanent formatting toolbar.
The package and executable are `tenrin-write`; the application is **Write**.

## Write 0.1.0 in the development desktop

Open a plain UTF-8 Markdown document, see its supported formatting in the
editor, edit it and save it explicitly. Type a heading marker followed by
space, a bullet or numbered-list marker, or complete inline bold, italic
and strikethrough markers to exercise the live transformations. A subset
of inline-code handling is experimental. Write pastes plain text only. Selection
formatting is under Actions. Ctrl+F finds text; Ctrl+/ opens Actions.
The application is self-contained, offline, and uses the current Tenrin
mode and text size from the shared design kit. The desktop opens Markdown
in Write by default. Super + Shift + W opens a new document. The main
CLI integration is still pending.

### Protecting documents

The Qt rich document model can normalise or drop Markdown constructs.
For this development version, an import is compared byte-for-byte against
its reserialised Markdown. If different, the user must save edits as a
new file; never overwrite the original. Unchanged files aren't rewritten.
New names cannot overwrite existing files. An existing file is compared
with its original bytes both before saving and just before atomic
replacement using QSaveFile. This is not a cross-process locking protocol.
Files have an 8 MiB development limit. Remote and local image rendering
is disabled for this slice; HTML is not interpreted. For trials use copies.

After an edit a private Markdown recovery draft is scheduled after 800 ms
of inactivity in `$XDG_STATE_HOME/tenrin/write/recovery` (default
`~/.local/state/tenrin/write/recovery`). The Actions menu can open a draft
as a new untitled document. This is not autosave to the original or a
backup. A crash before a checkpoint can lose the latest changes; recovery
drafts left by abnormal exits remain until the person removes them.
Normal explicit save or confirmed discard removes the current draft.

## Build and test

Build in a clean Arch container or a virtual machine, not on a computer
you rely on. From the repo root in an environment with Qt 6.8+, Qt Quick, CMake and Ninja:

```sh
cmake -S packages/tenrin-write -B build-write -G Ninja
cmake --build build-write
ctest --test-dir build-write --output-on-failure
```

Try a disposable file inside the graphical development VM:

```sh
work="$(mktemp -d)"
printf '# A quiet page\n\nA **Markdown** document.\n' > "$work/example.md"
build-write/tenrin-write "$work/example.md"
```

For package review, the source archive is made from the exact committed
branch with `bash packages/tenrin-write/make-source.sh`. Run the usual
package and container checks and inspect .SRCINFO with makepkg.

## Remaining checks

The [roadmap](../../docs/ROADMAP.md) says what comes next for Write.
Use disposable copies until the following checks are complete.

- Check heading and list continuation, formatting boundaries, cursor movement
  and undo with real documents. Compare the saved Markdown with the original.
- Check keyboard and pointer access, focus and screen-reader names at every
  text size in both modes, including a small tiled window.
- Exercise failed saves, external edits and cancellation in the running app.
  After a forced exit, use Actions to recover a draft as an untitled document.
  Confirm the original stays untouched.
- Check plain-text paste and blocked image requests with networking disabled.
  Measure launch and typing latency and check scrolling and fonts in Hyprland.

Further work includes inline formatting, lists, task boxes, tables, local
images, links, spellchecking, replace, export, outline, zoom, fullscreen
and integration with the `tenrin` command.

## Design references

Typora, Omawrite and MarkText served as interaction references. Write uses
no source code or artwork from those editors.

## Undo

To remove the integration from a build, take Write out of `tenrin-desktop` (its dependency and shortcuts)
and rebuild the affected packages together. Existing users who have already
run the shortcut migration need a new migration to refresh Tenrin’s copy of
the keys. Preserve personal bindings, documents and recovery drafts.

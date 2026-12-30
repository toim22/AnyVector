# AnyVector — Architecture

AnyVector is a vector graphics editor for Windows and Linux written in Rust. Its interface is kept as
data (see `ui/` below), and `docs/STATUS.md` says what each version brought.

## Workspace

| Crate | Role |
|---|---|
| `vector-core` | Document model: pages, layers, objects (rectangles, ellipses, polygons, spirals, curves, text, images, groups, PowerClips, tables, dimensions, connectors, blends, symbols), styles, effects, geometry (booleans, offsets, flattening), editable node paths, text layout, units, undo history and the editing operations (`ops`). |
| `vector-render` | CPU renderer on tiny-skia, used for the drawing window, export, printing and thumbnails. Handles gradients, patterns, mesh fills, transparency, merge modes, shadows, contours, extrusions, envelopes, distortions, bitmap effects and lenses. |
| `vector-io` | File formats: `.cdr` (AnyVector's own zip container, which CorelDRAW does not open: drawing JSON, XMP metadata, embedded fonts/ICC profiles, thumbnail), CorelDRAW's own `.cdr` and `.cdt` (read only, told apart by content), CMX (read, and written as the copy for CorelDRAW), legacy native `.vct`, SVG import/export, PDF export, PNG/JPEG/BMP/TIFF/WebP raster import/export. |
| `anyvector` | The egui/eframe application (binary `anyvector.exe`). |
| `xtask` | Build helpers (`cargo run -p xtask -- <command>`): `brand` draws the icon, logo and installer pictures from the brand SVGs; `licenses` writes the Legal Notices text; `versions` writes the README's list of versions and the texts of the releases. |

## Application (`crates/anyvector/src`)

- `app.rs`: `AnyVectorApp`, the window layout (menu bar, standard toolbar, property bar, toolbox, palette, dockers, status bar, document tabs, drawing window).
  No frame is drawn while the window is minimized; `App::logic` runs then too: it makes the backups, and brings the
  window back when there is something to ask before it closes.
- `commands.rs`: the `Cmd` enum. Every menu item, button and shortcut produces a `Cmd`. `app.run(cmd)` queues it and `exec.rs` executes it. Commands are serializable, so the script recorder can replay them.
- `ui/`: the interface as data. `data.rs` lists every menu, right-click
  menu, toolbar, toolbox flyout and property bar item by item, in order, with captions, access keys,
  shortcuts, tooltips, kinds and the selection states that enable each item. `bind.rs` says what AnyVector does with
  each item (its `Cmd`, and its checked, enabled and caption state). Items without a binding
  say the feature is not available yet.
- `icons.rs`: AnyVector's own icon drawings (24×24 SVG fragments), by the names `data.rs` uses.
- `menus.rs` (menu bar, submenus, right-click menus), `cmdbar.rs` (toolbars and property bars drawn from the data),
  `propbar/` (the property bar fields AnyVector has: position, size, outline, corners, text, dimensions and the rest),
  `toolbox.rs`, `statusbar.rs`, `palette.rs`, `tabs.rs`, `welcome.rs` (the Welcome Screen): the UI chrome.
- `canvas.rs`: the drawing window. It owns the rulers (drag from a ruler to create guidelines), the cached page render (re-rendered only when the history revision, view or size changes), mouse-wheel zoom and scroll, middle-button pan, the page navigator, the page sorter and full-screen preview.
- `picture.rs`: the page render of a drawing window. While the view is zoomed or panned by hand, a worker thread
  draws it and the last one is shown moved and scaled.
- `opening.rs`: File ▸ Open reads files on a thread, one after the other, and the first page render comes from
  `picture.rs`; the window stays alive and says which file is being opened, and queued commands (the rest of a script)
  wait. `AnyVectorApp::open_path` does the same at once, for tests.
- `outside.rs`: bitmaps and inserted objects that are open in another program. It looks at their files once a second,
  and before a drawing is saved or closed; what was saved there goes into the object, in its own drawing, whichever is
  in front, also when that drawing was closed and opened again. It also opens the files that a drawing brings along or
  links to: one that can hold a program only after a question, as a drawing can come from anyone.
- `session_end.rs` (Windows): signing out or shutting down waits while there is something to save, and AnyVector asks.
- Writing a drawing (`exec.rs`, `file_copy.rs`, the automatic backups in `app.rs`): a file gets `doc_to_save`, not the
  window's own document, which is taken apart while a symbol, a rollover, a symmetry or a perspective group is open for
  editing. A file named after a drawing, a page or an object gets its name from `DocView::stem` or
  `vector_io::paths::name_for_file`: such names can hold a path, and a drawing can come from anyone.
- `renderer.rs`: what draws the window. It tries wgpu on the graphics card (DirectX 12, Vulkan), then eframe's OpenGL
  renderer (from OpenGL 2 on), then wgpu on the software adapter (WARP, lavapipe), and says why in a message box when
  none works. Options ▸ Global ▸ General ▸ Use hardware acceleration turned off puts the software adapter first;
  "Drawing method" there and `ANYVECTOR_RENDERER=gl` put OpenGL first. Help ▸ System Info ▸ Display says why the ways
  before didn't work. WARP gets a shader without a sampler (`vendor/egui-wgpu`), which draws the window about 3 times as fast.
- `tools/`:
  - `ids.rs`: tool list, flyout groups, names, icons and shortcuts.
  - `interact.rs`: pointer handling for every tool, plus snapping and text-editing keys.
  - `overlay.rs`: on-canvas feedback such as handles, nodes, guides, grid, previews, the caret and snap marks.
  - `shapes.rs`: the Common Shapes library.
  - `mod.rs`: tool state, node operations, corner rounding and text insertion.
- `dialogs/`: modal dialogs. `options.rs` is the Options dialog with every page from the screenshots; `new_doc.rs` is Create a New Document; `forms.rs` holds Export, Print, Trace, Script editor and the others.
- `templates.rs`: the templates that come with AnyVector (File ▸ New from Template), drawn with their texts in the interface language.
- `about.rs`, `sysinfo.rs`: Help ▸ About AnyVector with System Info and Legal Notices.
- `dockers/`: right-side dockers such as Properties, Objects, Transform, Align and Text.
- `trace.rs`: bitmap-to-vector tracing (k-means colour quantization, region cleanup, contour following, curve fitting).
- `scripting.rs`: macro recording and scripts.
- `ai.rs`: the optional AI Generate feature. It reads the API key from an environment variable (Options ▸
  Privacy ▸ Save Key writes it to the user's Windows environment, never to the settings file).
- `settings.rs`: persisted application settings in `%APPDATA%\AnyVector` (moved from `%APPDATA%\Vector` once).
- `i18n.rs`: the interface languages (see below).
- `updater.rs`: Help ▸ Updates and the background check (see below).
- `bugreport.rs`: the Report a Bug and Submit Ideas and Feedback forms. They create a GitHub issue labeled `bug` or
  `enhancement` with `gh` when it is signed in, or open a prefilled issue page otherwise.

## Languages

The interface is written in English, and translations are looked up when text is drawn:

- `vendor/egui` is egui 0.37.0 with one addition, `egui::set_text_translator`. Every label, button, menu item and
  painted text passes through it. Text the user types (`TextEdit` contents) does not.
- `i18n.rs` registers the translator. It looks up `assets/i18n/<lang>.tsv` (English, tab, translation): exact
  match, then without surrounding spaces, trailing `...`, `:`, `.` or `?`, then line by line, then templates where
  `{}` stands for a number or name (`Página {} de {}`). Access keys (`&Arquivo`) are kept.
- The languages are en-US, zh-CN, zh-TW,
  cs-CZ, nl-NL, fr-FR, de-DE, it-IT, ja-JP, pl-PL, pt-BR, ru-RU, es-ES, sv-SE, tr-TR; and Esperanto, eo (#173). Without a setting AnyVector
  follows Windows' display language (`Lang::from_langid`), English when it has no translation for it.
- pt-BR is the reference translation. `python xtask/i18n.py .` lists every interface string in
  `target/i18n/strings.tsv` and the ones pt-BR doesn't translate in `target/i18n/missing-pt-BR.tsv` (the strings
  left untranslated are names and codes: file names, registry paths, device and paper names, brand palettes).
  `python xtask/i18n_check.py . <code>` checks another language against pt-BR's keys (missing strings,
  placeholders, line breaks, access keys); the `dictionaries_parse` test checks the same.
- Chinese and Japanese captions put the access key in parentheses (`文件(&F)`). Segoe UI has no CJK characters, so
  `i18n::add_fonts` adds Microsoft YaHei (Yu Gothic for Japanese, Microsoft JhengHei for Traditional Chinese) at
  the end of every font family; the fonts are installed again when the language changes.
- The language is Options ▸ Global ▸ General ▸ User interface language; empty means "follow Windows". The
  installer writes its language page's choice to `HKCU\Software\AnyVector\Language` (or HKLM for all users) with
  a stamp, and AnyVector applies it once on the next start.

## Updates

`updater.rs` reads the latest GitHub release of `toim22/AnyVector` (anonymously, or through `gh` when the repository
is private) and looks for an asset ending in `-setup.exe`. Every start checks on a background thread, so the start
is not delayed, and nothing is shown unless a newer version is found. Then a message says so, and OK installs it
(Later asks again at the next start). Options ▸ Global ▸ General ▸ Allow product updates chooses whether the setup
also downloads in the background meanwhile (keep the product up to date: OK then installs at once), downloads only
after OK (check and let me choose), or whether AnyVector never checks on its own. A setup already downloaded at an
earlier start is used again when its size matches the release's. Installing closes AnyVector normally (asking to
save drawings), runs the setup with `/SILENT /CLOSEAPPLICATIONS /RELAUNCH=1`, and the setup starts AnyVector again.

## Data flow

1. Input goes either to `shortcuts::handle` (keys → `Cmd`) or to `canvas::drawing_window` (pointer → `tools::handle_input`).
2. Tools change the document through `DocView::modify(label, |doc, selection| …)`, which records one undo step. Live drags (node editing, envelopes, brushes) record one checkpoint when the drag starts, then update the document directly.
3. The canvas re-renders when `history.revision` changes. The overlay is drawn every frame on top of the cached render.

## Coordinates

- Document units are points (1/72 in), with y pointing down.
- At 100% zoom, one point is 96/72 screen pixels.
- Each object stores its local geometry in the box (0,0)–(w,h) and is placed by its `transform`.

## Tests

```bash
cargo test --workspace
```

The visual tests are GPU snapshot tests: renders of the window, every menu, right-click menu, toolbar, flyout and
property bar, the Welcome Screen pages and an icon sheet, plus a smoke test that drives every tool with simulated
mouse input. They write their images to `target/visual/`.

```bash
cargo test -p anyvector visual -- --ignored --test-threads=1
```

## Brand assets

The two SVGs in `crates/anyvector/assets/brand/` are the sources:

- `anyvector-icon.svg` (the airship on its rounded dark tile) is the program icon: `anyvector.ico` (19 sizes, embedded in
  the exe and used for its window, shortcuts and file types; a release build stops without it), `icon-256.png` (the
  window's icon on Linux) and the installer's small picture.
- `anyvector-logo.svg` (the airship alone) is the logo: `logo.png` (splash screen, About box) and the installer's side
  picture (light and dark, six display scales).

After changing an SVG, run `cargo run -p xtask -- brand`.

## Building the installer

```bash
cargo build --release -p anyvector
"$LOCALAPPDATA/Programs/Inno Setup 6/ISCC.exe" installer/AnyVector.iss
```

The release program needs no Visual C++ Redistributable: `crates/anyvector/build.rs` links the part of the C runtime
that isn't in Windows itself (`VCRUNTIME140.dll`) into release builds. Debug builds and tests use the DLL as before.

The version comes from the workspace `Cargo.toml`, and the installer is written to `dist/AnyVector-<version>-setup.exe`.
It installs per user without an administrator prompt (or for all users if chosen), adds AnyVector to "Open with" for
`.cdr` (making it the default for `.cdr` is an unchecked option, because CorelDRAW may own that type), opens `.vct`
files, and keeps the install folder and choices on updates. Updating an install made while the program was called
Vector moves it from its `Vector` folder to an `AnyVector` folder next to it and replaces the Vector shortcuts in the
Start menu and on the desktop.

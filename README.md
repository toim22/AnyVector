<p align="center">
  <img src="crates/anyvector/assets/logo.png" alt="AnyVector logo" width="360">
</p>

<h1 align="center">AnyVector</h1>

<p align="center">
  <strong>Professional vector graphics for Windows and Linux, with the workspace CorelDRAW users already know.</strong>
</p>

<p align="center">
  <img alt="Windows 10 and 11, 64-bit" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-2b3242">
  <img alt="Linux x86-64, beta" src="https://img.shields.io/badge/Linux-x86--64%20(beta)-2b3242">
  <img alt="16 languages" src="https://img.shields.io/badge/languages-16-43c35a">
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-f57c00">
</p>

<p align="center">
  <img src="docs/screenshots/01_pick_objects.png" alt="AnyVector with a poster open, the Pick tool and the Objects docker" width="100%">
</p>

<p align="center">
  <a href="#latest-versions"><strong>Download AnyVector</strong></a>
  ·
  <a href="https://github.com/toim22/AnyVector/issues">Report a bug or share an idea</a>
</p>

## Latest versions

<!-- versions: cargo run -p xtask -- versions -->
| System | Latest version | Download |
| --- | --- | --- |
| **Windows** | [0.8.2](https://github.com/toim22/AnyVector/releases/tag/v0.8.2-windows) | [Setup](https://github.com/toim22/AnyVector/releases/download/v0.8.2-windows/AnyVector-0.8.2-windows-x64-setup.exe) |
| **Linux (beta)** | [0.2.1](https://github.com/toim22/AnyVector/releases/tag/v0.2.1-linux) | [AppImage](https://github.com/toim22/AnyVector/releases/download/v0.2.1-linux/AnyVector-0.2.1-linux-x86_64.AppImage) · [.deb](https://github.com/toim22/AnyVector/releases/download/v0.2.1-linux/AnyVector-0.2.1-linux-amd64.deb) |
<!-- /versions -->

Each system has its own version numbers and gets its own updates. Click a version to see what is new in it.

---

## Why AnyVector

Learning a new drawing program takes weeks you don't have. AnyVector skips that: its menus, toolbars, tools, property
bars, dockers and dialogs follow the CorelDRAW 2026 layout item by item, with the same captions, shortcuts and order.
Your muscle memory works on day one.

- **Familiar from the first click.** All 12 menus, 60 tools with their property bars, the toolbox with 15 flyouts,
  right-click menus and dockers are where you expect them.
- **Opens your work.** Reads the `.cdr` files and templates of every CorelDRAW version, plus SVG, PDF, DXF and the common
  bitmap formats. AnyVector saves its drawings in a `.cdr` format of its own, which CorelDRAW can't open; for CorelDRAW,
  save a CMX copy (**File ▸ Save As**, or the button in the note after saving).
- **Fast and lightweight.** A single native program written in Rust. No account, no cloud sign-in, no
  subscription screens.
- **Your language.** The whole interface is available in 16 languages, the 15 that CorelDRAW
  offers and Esperanto: English, Chinese (Simplified and Traditional), Czech, Dutch, French, German, Italian, Japanese, Polish, Brazilian Portuguese,
  Russian, Spanish, Swedish, Turkish and Esperanto. You can switch languages instantly without restarting.
- **Always up to date.** AnyVector checks for new versions in the background and installs them when you close it,
  after asking you to save your drawings.

## Screenshots

The tools you use every day in CorelDRAW, in the same places and with the same names.

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/02_shape_tool.png" alt="Shape tool editing the nodes of a curve"><br><b>Shape tool.</b> Edit nodes and curve segments, with the node property bar and the Properties docker.</td>
    <td width="50%"><img src="docs/screenshots/06_effects.png" alt="Blend, Contour, Drop Shadow and Extrude effects"><br><b>Interactive effects.</b> Blend, Contour, Drop Shadow and Extrude, live on the canvas, with the Blend docker.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/04_text.png" alt="Text tool with the Text docker"><br><b>Text tool.</b> Artistic and paragraph text, with the Text docker's character, paragraph and frame settings.</td>
    <td><img src="docs/screenshots/07_powertrace.png" alt="PowerTRACE dialog tracing a bitmap"><br><b>PowerTRACE.</b> Turn bitmaps into editable vectors, with a before-and-after preview.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/05_effects_menu.png" alt="The Effects menu"><br><b>Familiar menus.</b> The Effects menu, item for item, with its bitmap effects and CorelDRAW shortcuts.</td>
    <td><img src="docs/screenshots/09_image_adjustment_lab.png" alt="Image Adjustment Lab"><br><b>Image Adjustment Lab.</b> Temperature, tint, saturation, tones and a live histogram.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/08_print_preview.png" alt="Print Preview"><br><b>Print Preview.</b> Print styles, fitting, invert and mirror, before anything reaches the printer.</td>
    <td><img src="docs/screenshots/03_light_theme.png" alt="Light theme with the Color docker"><br><b>Light and dark themes.</b> Shown here in Light, with the Color docker's CMYK picker.</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/10_welcome.png" alt="The Welcome screen" width="50%"><br><b>Welcome screen.</b> Start a document, open a template or pick a workspace.</td>
  </tr>
</table>

## Features

### Drawing and editing
- Pick, Free Transform and Shape tools, Freehand, Bézier, Pen, B-Spline, Polyline, 3-Point Curve, LiveSketch, Smart
  Drawing, Artistic Media and Painterly Brush.
- Rectangles, ellipses, polygons, stars and spirals, plus dimension and connector tools.
- Interactive effects: Blend, Contour, Distort, Drop Shadow, Envelope, Extrude and Transparency.
- Interactive Fill, Mesh Fill, Smart Fill and the eyedroppers.
- Symmetry and Perspective drawing modes.

### Text and tables
- Artistic and paragraph text with tabs, columns, bullets, numbering, drop caps, hyphenation and linked frames.
- Spell check, Grammatik, Thesaurus and QuickCorrect, using the Windows spell checker, or the system's
  Hunspell dictionaries on Linux.
- Tables with cell selection, merging, splitting and row and column editing.

### Effects and bitmaps
- 120 bitmap effects that you can edit in the Properties docker and see live on the canvas.
- PowerTRACE, Remove Background, Image Adjustment Lab, Straighten Image, Resample and color mode conversion.

### Output
- Publish to PDF with PDF/X and PDF/A, passwords and permissions.
- Export for Office, Web and WordPress.
- Full print dialog with Print Preview, Prepress options and Print Merge. In **File ▸ Print Preview**, turn on
  **Print tiled pages** to print a large drawing across multiple sheets. Set the overlap and tiling marks,
  then click a tile in the grid or use Page Up and Page Down to inspect each sheet.

### Workspace
- Workspaces for Default, Lite, Touch, Illustration, Page Layout and Adobe Illustrator users, plus your own.
- Every docker in Window ▸ Dockers, color palettes with a Palette Editor, multiple windows per drawing, and offline
  Help with a User Guide generated from the program itself.

## Installing on Windows

1. Download the Windows setup, `AnyVector-<version>-windows-x64-setup.exe`, from [Latest versions](#latest-versions).
2. Run it. No administrator rights are needed, because AnyVector installs for your user by default. You can also
   choose to install it for all users.
3. Choose the language AnyVector should start in. You can change it later in
   Tools ▸ Options ▸ Global ▸ General.

The setup can add AnyVector to "Open with" for `.cdr` files and can open `.vct` and SVG files.

**Requirements:** Windows 10 or 11, 64-bit.

## Installing on Linux (beta)

The Linux version has the same interface and file formats as the Windows one. It is a beta, with its
own version numbers. [Latest versions](#latest-versions) has two files for it. Use one of them.

### AppImage (any distribution)

1. Download `AnyVector-<version>-linux-x86_64.AppImage` to a folder you can write to.
2. Make it executable and start it:

```bash
chmod +x AnyVector-*-linux-x86_64.AppImage
```

```bash
./AnyVector-*-linux-x86_64.AppImage
```

It uses the system's graphics drivers and fonts and registers no file types. The AppImage updates itself: AnyVector
downloads a new version, checks it, and replaces the file when you close it, after asking you to save your drawings.
If the system has no FUSE, start it with `--appimage-extract-and-run`.

### Debian and Ubuntu package

```bash
sudo apt install ./AnyVector-<version>-linux-amd64.deb
```

It adds AnyVector to the applications menu, opens `.vct` drawings and is offered in "Open with" for `.cdr`, SVG and the
other formats it reads. Remove it with `sudo apt remove anyvector`. AnyVector tells you when a new version is
out; install the new package the same way.

**Requirements:** a 64-bit (x86-64) distribution with glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36 or newer),
on X11 or Wayland, with Vulkan or OpenGL. File dialogs need `xdg-desktop-portal` (every current desktop has it) or
`zenity`.

| For | Install |
| --- | --- |
| Printing | CUPS (`cups-client`) |
| Spell check | the Hunspell dictionary of your language, such as `hunspell-en-us` |
| Scanning | `sane-utils` |
| Drawings made with Windows fonts | `fonts-liberation`, `fonts-crosextra-carlito`, `fonts-crosextra-caladea` |

Known limits of the beta: files can't be dragged into the window on Wayland (they can on X11), and printing and scanning
have not been tried with every device.

## Build from source

You need [Rust](https://rustup.rs) (stable) and, to build the installer, [Inno Setup](https://jrsoftware.org/isinfo.php) 6.7 or later.

```bash
cargo build --release
```

```bash
cargo test
```

On Windows the program is built to `target\release\anyvector.exe`. To package it, compile `installer\AnyVector.iss` with
Inno Setup (`ISCC.exe installer\AnyVector.iss`), which writes `dist\AnyVector-<version>-setup.exe`. On Linux, `packaging/linux/build.sh`
builds the `.deb` and the AppImage (it needs `dpkg-dev` and `squashfs-tools`).

| Folder | What's inside |
| --- | --- |
| `crates/anyvector` | The program: interface, tools, dialogs and dockers |
| `crates/vector-core` | Document model, geometry, styles, text layout and undo history |
| `crates/vector-render` | Rendering and bitmap effects |
| `crates/vector-io` | File formats: `.cdr`, `.vct`, SVG, PDF, DXF and bitmaps |
| `xtask` | Build helpers for brand assets, interface data and coverage reports |
| `installer` | The Inno Setup script and wizard images |
| `packaging/linux` | The AppImage and `.deb`: build script, desktop files, icons and file types |
| `docs` | Architecture, status, coverage and release notes |

## Project status

AnyVector runs on Windows and, as a beta, on Linux (see [Latest versions](#latest-versions)).
It opens drawings saved by every version of CorelDRAW, from CorelDRAW 1 to 2026, and Corel clipart, and saves
CorelDRAW-compatible CMX copies. See [docs/STATUS.md](docs/STATUS.md) for progress and
[docs/COVERAGE.md](docs/COVERAGE.md) for the item-by-item list of what is complete. Known limits:

- Licensed palette books (PANTONE, TRUMATCH and others) are not included.
- Workspaces exported from CorelDRAW (`.cdws`) can't be imported yet.
- Some dockers and dialogs show controls that aren't active yet.

## Feedback

Use **Help ▸ Submit Ideas and Feedback** or **Help ▸ Report a Bug** inside AnyVector, or open an
[issue](https://github.com/toim22/AnyVector/issues).

## License

Copyright © AnyVector Team. All rights reserved. AnyVector is proprietary software. The open-source components it
includes are listed with their licenses in Help ▸ About AnyVector ▸ Legal Notices.

<sub>CorelDRAW, Grammatik, PowerTRACE and PANTONE are trademarks of their respective owners. AnyVector is an independent
product and isn't affiliated with or endorsed by them.</sub>

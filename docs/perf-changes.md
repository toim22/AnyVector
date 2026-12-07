# Performance work: change log (for the PR)

Measured with `#[ignore]` benchmarks, release build, 1920x1080 viewport:
- `cargo test -p vector-render --release --test perf_large_drawing -- --ignored --nocapture` (synthetic)
- `ANYVECTOR_PERF_FILE=<file.cdr> cargo test -p vector-io --release --test perf_real_file -- --ignored --nocapture` (real file, read-only)

## 1. PowerClip: layer and mask sized to the frame (`vector-render/src/lib.rs`)
Each PowerClip allocated a layer and a mask the size of the whole viewport. Now they cover the frame's
bounding box plus a 256 px margin (effects and lenses in the contents read past the frame's edge); empty
frames allocate nothing for contents.
- `Pl_213_M293, M294.cdr` (143 objects, 4 photos in PowerClips): fit redraw 141 ms -> ~72 ms.
- Output vs. the old code: max difference 1/255 on ~1000 px (rounding).
- Tried and dropped: half-size mip copies of big bitmaps (no gain, slower first draw).
- Known, not changed: bevel "to center" depth depends on the (cropped) layer size; existed before.

## 2. Pan/zoom: stale texture while the view moves (`anyvector/src/canvas.rs`, `docview.rs`)
The page was re-rendered synchronously on the UI thread at every wheel/drag step. Now, when only zoom or
origin changed, the cached texture is drawn moved and stretched to the new view, and the real redraw happens
after the view has rested for 140 ms. Edits, resize and any forced redraw (`cache.key == 0`) still render at once.
- User-tested on `Pl_213`: much smoother zoom in/out.

## 3. Tiny objects: bounding-box fill instead of the full path (`vector-render/src/lib.rs`, `tiny_object`)
A plain shape (path/rect/ellipse/polygon, solid fill or plain outline, no effects, transparency, blend mode,
dimming, wireframe or hinting) whose device bounding box is under 1 px in both directions is drawn as its
bounding box in its color; the anti-aliased coverage stands in for its size.
- `Pl_001-017_geo_.cdr` page 1 (45,254 objects), `fast` profile: zoomed out x0.25 203 -> 142 ms, x0.1 187 -> 122 ms.
- At "fit" (objects >1 px) nothing changes (pixel-identical). Zoomed out x0.25 / x0.1: ~60 of 2.07 M pixels differ
  (max 81/255).
- Remaining cost is per-curve work (bounding box of each curve, ~1.5-4 us per object).

## 4. Cheap bounds for culling (`vector-core/src/object.rs` `quick_bounds`, `vector-render/src/lib.rs`)
`render_object` called `visual_bounds()` for every object on every redraw; for a curve that builds a `BezPath`
and finds the extrema of every segment. `quick_bounds()` takes the box of the node and control points (no
allocation, may be a little larger) and the cull uses it. Pixel-identical output.
- `Pl_001-017_geo_.cdr` page 1 (45,254 objects, `fast` profile, best of 5): zoomed out x0.25 103 -> 71 ms,
  x0.1 90 -> 59 ms, x16 33 -> 20 ms; pagina intreaga unchanged (~175 ms, rasterizing dominates).
- Per pass over 45k objects: `visual_bounds` 28.5 ms, `quick_visual_bounds` 8.2 ms, `world_path` 26.8 ms.

## 5. Objects docker: rows cached and only the visible ones drawn (`anyvector/src/dockers/objects.rs`)
With a drawing of 45,254 objects open, the Objects docker took ~680 ms of every frame (it built a row, with its
name, for every object each frame and drew all of them), which is why the whole program stuttered whatever the user did.
Now the rows are kept (`cached_rows`) until the document revision, selection, filter, folds or view settings
change, and the tree draws only the rows in view (the others are space of their height; a row to scroll to is
scrolled to by its place).
- `Pl_001-017_geo_.cdr` page 1, `fast` profile: Objects docker 680 ms -> ~10 ms per frame.
- Found with the frame profiler: `ANYVECTOR_PROF=1 anyvector.exe file.cdr` prints the steps of every frame over 25 ms
  (`src/prof.rs`; per-docker times from `docker_content`).

## 6. Tried and dropped
- Half-size mip copies of big bitmaps: no gain, slower first draw.
- Rendering the window in horizontal bands on 16 threads: 235 -> 160 ms at fit but slower at other zooms
  (80 -> 120 ms at x16) and not pixel-identical (~2000 px differ, max 100/255). Removed.

## 7. Faster test builds (`Cargo.toml` profile `fast`, `scripts/dev-watch.ps1`)
`cargo build --profile fast -p anyvector`: incremental rebuild after a source change ~15 s (release: ~5 min).
`scripts\dev-watch.ps1 ["drawing.cdr"]` rebuilds and restarts the app on every source change.

## Benchmarks added
- `crates/vector-render/tests/perf_large_drawing.rs`, `crates/vector-io/tests/perf_real_file.rs`

## Other fixes found while testing the geo plates
- **Picking:** a bitmap (or text/table) was picked from as far as `tolerance x scale` away: the 3 pt click tolerance
  was added in the object's own units, and Corel imports give bitmaps 1 x 1 own units scaled to ~480 pt by the
  transform, so a click up to ~1440 pt away (also off the page) picked it, and inside a group the top bitmap took
  every Ctrl+click. `vector-core/src/document.rs` `hit_body` now divides the tolerance by the transform's scale.
  Test: `crates/vector-core/tests/pick_scaled_bitmap.rs`.
- **Ctrl+click in groups:** `Document::child_at` now takes what is really under the pointer (fill, outline, text) before an
  unfilled shape that only counts as filled ("treat all objects as filled"), so a frame over a legend's texts and icons no
  longer takes every Ctrl+click. Test: `an_unfilled_frame_does_not_hide_what_is_under_it`.
- **Objects docker:** it jumps to the selected object once (no animation) and then scrolls freely; before it scrolled
  back to the selection on every frame.
- **Font field (property bar):** type in it to filter the list (`fields::search_combo`); Up/Down, Enter, Escape.

## Text styles (Character, Paragraph, Frame)

Modeled on CorelDRAW's Object Styles docker.

- `vector-core`: `ObjectStyle.text: Option<TextStyleProps>` (kinds 4 Character, 5 Paragraph, 6 Frame; `#[serde(default)]`, old files unchanged), `TextObj.char_style/para_style/frame_style` links, `ParaProps`, `FrameProps`, `TextObj::apply_text_style`.
- Object Styles docker: New Style ▸ Character/Paragraph/Frame from the selected text, apply to the selection (a Character style to the selected characters while editing), editor for each kind, edits/renames/deletes reach linked texts; Apply to Style, Revert to Style and Break Link also handle text links; Find uses the new kind names.
- Test: `crates/vector-io/tests/roundtrip.rs::text_styles_roundtrip`.
- Not done yet: tab stops/bullets/drop cap editing in the docker; style inheritance (parent styles).

## VBA macros (GMS), first slice

Goal: run CorelDRAW GMS macros as they are. Clean-room: the format comes from [MS-OVBA], the object model from the type library installed with CorelDRAW (names and enum values only).

- New crate `vector-macro` (no dependencies): `cfb` (compound file reader), `ovba` (VBA project: decompression, modules, protection flags), `vba` (lexer, parser, interpreter over a `Host` trait; 20M-operation cap; `Shell`, `Declare`, `Kill`, file I/O and `CreateObject` stop the macro with an error).
- `anyvector/src/macros`: `CorelHost` (Application, Document, Page, Layer, Shape, ShapeRange, Selection, Curve, Nodes, Node, Fill, Outline subset; `cdr...` constants in `consts.rs`), `list`/`run`. A run is one undo step.
- Scripts docker: "VBA macros (GMS)" section: Import GMS (copies into `%APPDATA%\AnyVector\Macros`; the Corel folder is only read), Refresh, double-click a macro to run. The listing is read once and cached, not per frame. Locked projects run but their source is never shown.
- Tests: `crates/vector-macro/tests/vba.rs`; `macros::tests` (a twocircles-style macro gives two 20 mm circles on the ends of a line in one undo step).
- Unverified against real CorelDRAW: default unit (inch), y-up from the page's bottom-left corner, `PositionX/Y` = shape centre, rare unit factors. Not done: UserForms (two JQ_Match_Vectors class modules do not parse yet), InputBox dialog, most Shape members, binding Rhai to the same object model.

### VBA macros: second slice

- Interpreter: `ByRef` parameters (copy-in, copy-out), `Module.Proc(...)` calls, `ByVal` in call arguments, `GetSetting/SaveSetting/DeleteSetting` (kept in `%APPDATA%\AnyVector\Macros\settings.json`, not the registry), host methods that give values back in their arguments (`GetSize w, h`).
- Host: `Page/Shape/ShapeRange.GetSize/GetPosition/GetBoundingBox`, `Document.ReferencePoint`, `ClearSelection`, `Shape.AddToPowerClip`, `ActiveWindow.Refresh`, InputBox through the system's own input dialog.
- All the macros of the user's GMS folder except Match Vectors run on a test document (`macros::tests::real_gms_macros_run`, ignored, needs `AV_GMS_DIR`).
- Match Vectors (JQ_Match_Vectors) parses completely now but is a UserForm tool (form designer streams, WithEvents class modules, Win32 popup menus, selection-change events): not run yet.

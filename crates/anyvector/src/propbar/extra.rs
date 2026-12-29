//! The property bar items of the tools' options (Knife, Free Transform, eyedroppers, brushes,
//! interactive effects, presets, dimensions, anchors, tables, Painterly Brush, Variable Outline
//! and Impact), as on the reference bars.

use super::*;
use crate::dockers::extrude_pages::{live_key, type_icon, type_picture, TYPES};
use crate::settings::ToolOpts;
use crate::tools::PickTarget;
use vector_core::extrude;
use vector_core::object::{DimensionKind, DimensionObj, ExtrudeEffect, ObjAnchor, TextPlacement, TextWrap};
use vector_core::style::{ArrowHead, MeshFill, PaintOpts, VarWidth, WidthProfile};

// ----------------------------------------------------------------------------- catalogs

/// The Painterly Brush styles: one per category of the reference brush picker (name, bristles,
/// jitter, kind of mark: 0 bristles, 1 airbrush droplets, 2 particles, 3 solid ink).
pub const BRUSHES: &[(&str, u32, f64, u8)] = &[
    ("Acrylics", 18, 0.3, 0),
    ("Airbrushes", 1, 0.0, 1),
    ("Charcoal", 10, 0.9, 0),
    ("Digital Effects", 6, 0.2, 2),
    ("Fluid", 1, 0.0, 3),
    ("Glazing", 20, 0.15, 0),
    ("Gouache", 16, 0.25, 0),
    ("Inks", 1, 0.0, 3),
    ("Markers", 8, 0.05, 0),
    ("Oils", 22, 0.45, 0),
    ("Particles", 1, 0.0, 2),
    ("Pastels & Chalks", 12, 1.0, 0),
    ("Pencils", 4, 0.6, 0),
    ("Sponges", 1, 0.0, 1),
    ("Watercolor", 24, 0.5, 0),
];

/// The Painterly Brush textures.
const TEXTURES: &[&str] = &["Basic Paper"];

/// Wrap Paragraph Text styles (see `TextWrap::style`).
const WRAP_STYLES: &[(&str, &str)] = &[
    ("Contour - Follow", "Text flow left"),
    ("Contour - Follow", "Text flow right"),
    ("Contour - Follow", "Straddle text"),
    ("Square", "Text flow left"),
    ("Square", "Text flow right"),
    ("Square", "Straddle text"),
    ("Square", "Above/below"),
];

/// Interactive effects with presets: (name of the preset list, add button, delete button).
const PRESET_LISTS: &[(&str, &str, &str, &str)] = &[
    ("813ed9d7", "f5850e03", "5ead1328", "Blend"),
    ("5acbcefd", "039d2244", "1defdf14", "Contour"),
    ("310bb1c2", "3e302f0f", "f297c456", "Distortion"),
    ("35bd9145", "0493af63", "8177b259", "Drop Shadow"),
    ("dbddbac9", "25dee1f9", "2126303d", "Envelope"),
    ("8516079c", "985b6bd9", "813375b7", "Extrude"),
];

/// The buttons handled here (first 8 characters of the ids).
pub const OPTIONS: &[&str] = &[
    // copy fill, transparency, mesh, blend, contour, distortion, shadow, envelope, extrude,
    // variable outline; create envelope from; edit fill
    "4dcf2a37", "a8a6c42d", "8df3657e", "dd5af8cb", "9d709208", "2f4417e9", "516ee2d0", "8be5f02d", "07dc3eca", "e7012f38", "520dedcb", "7d6556d8",
    // anchors: adjust direction, relative to object, auto anchor, delete
    "12ef2b30", "ffa07044", "6fbe5a1c", "d739a433",
    // dimensions: dynamic, leading zero, show units, successive
    "9ac3d12d", "72e20c99", "53df355a", "5737196c",
    // dimension text position: above, through, below, centred, horizontal, boxed
    "c8a1a53c", "28d8568e", "d7b7eba5", "5f2ea512", "6e74de04", "afa15323",
    // 2-point line modes; bounding box; parallel drawing
    "b89fd3c3", "1177541a", "a13276b2", "695f2c4e", "d72f48f9",
    // painterly: recent brushes, clear brushstroke, glow, reset, simulate pressure
    "0f9000b8", "6991a64b", "54781c4f", "ad2026b7", "e6b9553c", "e07ed7aa", "3cf4519b",
    // artistic media: scale stroke with object
    "591470d1",
    // attract, repel, pen pressure; smear smooth/pointy; twirl counterclockwise/clockwise
    "da9516db", "d2b16417", "6a9ff0d4", "c8cbb8c3", "c74410b3", "905a5d79", "8170e2ce",
    // block shadow: from outline, overprint, remove holes, simplify
    "0716be92", "f4a6d423", "caa6fb02", "91bc026d",
    // shape tool: align, reflect H/V, scale, rotate and skew
    "cd8011f9", "96e26694", "b7a07a56", "f653f718", "762d3d22",
    // eraser: bearing, pressure, tilt
    "87af8609", "17b8a041", "799af3d5",
    // eyedroppers: 1x1, 2x2, 5x5, select/apply color, desktop, select/apply attributes
    "e4881124", "91b34c56", "7af2080a", "49516a0d", "09370f0c", "ec86b718", "993000fd", "b050ff73",
    // free transform: rotate, reflect, scale, skew, apply to duplicate, relative to object
    "621c73ce", "941a3a41", "eb1f9491", "143b0858", "a23d2963", "e8e55f3d",
    // blend: direct, clockwise, counterclockwise, loop, size acceleration
    "be22c363", "405eb330", "433e9a79", "d8caba2e", "e4fe39f3",
    // presets: add and delete (blend, contour, distortion, shadow, envelope, extrude)
    "f5850e03", "5ead1328", "039d2244", "1defdf14", "3e302f0f", "f297c456", "0493af63", "8177b259", "25dee1f9", "2126303d", "985b6bd9", "813375b7",
    // distortion: center, add new
    "c0fb7201", "bf2f69e7",
    // envelope: straight, single arc, double arc, unconstrained, keep lines, add new
    "8a02e4ac", "f0882029", "c0520835", "b1152b40", "aa101484", "859d5c48",
    // extrude: VP object/page
    "d14ebd33",
    // mesh: add intersection, sample color, smooth color
    "7013fef8", "31b56c69", "beda156f",
    // knife: 2-point, freehand, Bézier, auto-close
    "0ec919ce", "49267e28", "b1d188ac", "bae02747",
    // livesketch: single curve, include curves, preview
    "1c5d5247", "814120d3", "2b0b75b5",
    // pen: auto add-delete, preview; polyline: auto-close
    "e13098e3", "8773b075", "ed44512a",
    // roughen: pressure, use tilt; smudge: pressure, use bearing, use tilt
    "1278ed91", "9c039679", "eb67029a", "efea1ec5", "180274ad",
    // text: bullets, numbers, drop cap, increase/decrease indent, interactive OpenType
    "0e5a0244", "e5b22e08", "f996f05e", "d7afe122", "fa5e0a3e", "4f15d07d",
    // zoom to all pages
    "6069680e",
    // variable outline: add node, delete node, lock ratio, scale with stroke, clear nodes
    "410969c8", "fcad64a5", "561f2871", "30f94993", "301bf683",
    // impact: inner and outer boundary, randomize width, randomize spacing
    "18e49d94", "2e8ffd82", "b966bf66", "edcd7436",
];

// ----------------------------------------------------------------------------- helpers

fn to(app: &AnyVectorApp) -> &ToolOpts {
    &app.settings.topts
}

fn has<T>(app: &AnyVectorApp, f: impl Fn(&Object) -> Option<T>) -> bool {
    first(app, f).flatten().is_some()
}

fn copy_from(app: &mut AnyVectorApp, kind: u8) {
    if app.has_selection() {
        app.ts.pick_target = Some(PickTarget::CopyEffect { kind, clone: false });
    }
}

/// The blend selected, or the blend of the part shown on its own (#145).
fn blend_now(app: &AnyVectorApp) -> Option<vector_core::object::BlendObj> {
    crate::blendpath::target(app).map(|(_, b)| b)
}

fn edit_blend(app: &mut AnyVectorApp, f: impl Fn(&mut vector_core::object::BlendObj)) {
    crate::blendpath::edit(app, "Blend", f);
}

fn mesh_now(app: &AnyVectorApp) -> Option<MeshFill> {
    first_look(app, |o| if let Fill::Mesh(m) = &o.style.fill { Some(m.clone()) } else { None }).flatten()
}

/// The nodes of the selected patch of a mesh (all of them when none is selected).
fn mesh_nodes(app: &AnyVectorApp, m: &MeshFill) -> Vec<usize> {
    let n = m.cols + 1;
    match app.ts.table_cell.filter(|(r, c)| *r < m.rows && *c < m.cols) {
        Some((r, c)) => vec![r * n + c, r * n + c + 1, (r + 1) * n + c, (r + 1) * n + c + 1],
        None => (0..m.colors.len()).collect(),
    }
}

/// A palette color with the Mesh Fill tool goes to the selected patch (or every node) of the
/// selected mesh. False when the selection has no mesh fill.
pub fn mesh_palette_color(app: &mut AnyVectorApp, c: vector_core::Color) -> bool {
    if app.tool != ToolId::MeshFill || mesh_now(app).is_none() {
        return false;
    }
    edit_mesh(app, "Mesh Fill Color", |m, nodes| {
        for &i in nodes {
            if let Some(x) = m.colors.get_mut(i) {
                *x = c;
            }
        }
    });
    true
}

fn edit_mesh(app: &mut AnyVectorApp, label: &str, f: impl Fn(&mut MeshFill, &[usize])) {
    let Some(m) = mesh_now(app) else { return };
    let nodes = mesh_nodes(app, &m);
    edit_look(app, label, |o| {
        if let Fill::Mesh(m) = &mut o.style.fill {
            f(m, &nodes);
        }
    });
}

fn dim_flag(app: &AnyVectorApp, get: fn(&DimensionObj) -> bool, dflt: fn(&ToolOpts) -> bool) -> bool {
    dimension_now(app).map(|d| get(&d)).unwrap_or_else(|| dflt(to(app)))
}

/// Set an option of the selected dimensions, or of the dimensions drawn next.
fn set_dim(app: &mut AnyVectorApp, f: impl Fn(&mut DimensionObj), t: impl FnOnce(&mut ToolOpts)) {
    if dimension_now(app).is_some() {
        edit_sel(app, "Dimension", |o| {
            if let ObjKind::Dimension(d) = &mut o.kind {
                f(d);
            }
        });
    } else {
        t(&mut app.settings.topts);
    }
}

/// The text position of the selected dimensions (the first one's), callouts left out; none
/// without a dimension in the selection.
fn dim_text_now(app: &AnyVectorApp) -> Option<DimensionObj> {
    let d = app.doc()?;
    d.selection.iter().filter_map(|id| d.doc.find(*id)).find_map(|o| match &o.kind {
        ObjKind::Dimension(x) if x.kind != DimensionKind::Callout => Some(x.clone()),
        _ => None,
    })
}

/// The Text Position options (#150): (placement, centred, horizontal, boxed) of the selected
/// dimensions, else of the dimensions drawn next.
fn dim_text_opts(app: &AnyVectorApp) -> (TextPlacement, bool, bool, bool) {
    match dim_text_now(app) {
        Some(d) => (d.placement, d.text_centered, d.horizontal_text, d.boxed_text),
        None => {
            let t = to(app);
            (t.dim_placement, t.dim_text_centered, t.dim_horizontal_text, t.dim_boxed_text)
        }
    }
}

/// (enabled, checked) of a Text Position option. Callouts have no dimension line, so the options
/// are off for them; an angular dimension's value is always level, so Force Text Horizontal is
/// off for it.
fn dim_text_state(app: &AnyVectorApp, key: &str) -> (bool, bool) {
    let sel: Vec<&DimensionObj> = app
        .doc()
        .map(|d| d.selection.iter().filter_map(|id| d.doc.find(*id)).filter_map(|o| if let ObjKind::Dimension(x) = &o.kind { Some(x) } else { None }).collect())
        .unwrap_or_default();
    let lines = sel.iter().filter(|d| d.kind != DimensionKind::Callout).count();
    let mut on = app.has_doc() && (sel.is_empty() || lines > 0);
    if key == "6e74de04" && !sel.is_empty() && sel.iter().all(|d| matches!(d.kind, DimensionKind::Angular | DimensionKind::Callout)) {
        on = false;
    }
    let (p, centred, horizontal, boxed) = dim_text_opts(app);
    let checked = match key {
        "5f2ea512" => centred,
        "6e74de04" => horizontal,
        "afa15323" => boxed,
        _ => Some(p) == placement_of(key),
    };
    (on, checked)
}

fn placement_of(key: &str) -> Option<TextPlacement> {
    match key {
        "c8a1a53c" => Some(TextPlacement::Above),
        "28d8568e" => Some(TextPlacement::Through),
        "d7b7eba5" => Some(TextPlacement::Below),
        _ => None,
    }
}

/// Set a Text Position option on the selected dimensions (one undo step), or on the dimensions
/// drawn next when none is selected.
fn set_dim_text(app: &mut AnyVectorApp, f: impl Fn(&mut DimensionObj), t: impl FnOnce(&mut ToolOpts)) {
    if dim_text_now(app).is_some() {
        edit_sel(app, "Dimension", |o| {
            if let ObjKind::Dimension(d) = &mut o.kind {
                if d.kind != DimensionKind::Callout {
                    f(d);
                }
            }
        });
    } else {
        t(&mut app.settings.topts);
    }
}

fn press_dim_text(app: &mut AnyVectorApp, key: &str) {
    let (p, centred, horizontal, boxed) = dim_text_opts(app);
    match key {
        "5f2ea512" => set_dim_text(app, |d| d.text_centered = !centred, |t| t.dim_text_centered = !centred),
        "6e74de04" => set_dim_text(app, |d| d.horizontal_text = !horizontal, |t| t.dim_horizontal_text = !horizontal),
        "afa15323" => set_dim_text(app, |d| d.boxed_text = !boxed, |t| t.dim_boxed_text = !boxed),
        _ => {
            // a radio: choosing the placement already set changes nothing (no empty undo step)
            if let Some(v) = placement_of(key).filter(|v| *v != p) {
                set_dim_text(app, |d| d.placement = v, |t| t.dim_placement = v);
            }
        }
    }
}

/// The selected anchor: object, index and anchor.
fn anchor_now(app: &AnyVectorApp) -> Option<(vector_core::ObjId, usize, ObjAnchor)> {
    let (id, i) = app.ts.anchor_sel?;
    let o = app.doc()?.doc.find(id)?;
    Some((id, i, *o.effects.anchor_list().get(i)?))
}

/// Change the anchors of an object (its geometric anchors become editable ones first).
pub fn edit_anchors(app: &mut AnyVectorApp, label: &str, id: vector_core::ObjId, f: impl FnOnce(&mut Vec<ObjAnchor>)) {
    let Some(d) = app.doc_mut() else { return };
    d.modify(label, |doc, _| {
        if let Some(o) = doc.find_mut(id) {
            if o.effects.anchors.is_empty() {
                o.effects.anchors = o.effects.anchor_list();
            }
            f(&mut o.effects.anchors);
        }
        doc.update_connectors();
    });
}

fn painterly_now(app: &AnyVectorApp) -> bool {
    first_look(app, |o| matches!(o.style.outline.profile, Some(WidthProfile::Painterly { .. }))).unwrap_or(false)
}

/// The settings of the Painterly Brush from the property bar.
pub fn paint_opts(t: &ToolOpts) -> PaintOpts {
    let b = t.paint_brush.min(BRUSHES.len() - 1);
    PaintOpts { brush: b as u32, alpha: t.paint_alpha, glow: t.paint_glow, taper: t.paint_taper, density: t.paint_density, tilt: t.paint_tilt, tilt_dir: t.paint_tilt_dir, texture_strength: t.paint_texture_strength, mark: BRUSHES[b].3 }
}

/// The Painterly profile of a new stroke.
pub fn painterly_profile(t: &ToolOpts, seed: u32) -> WidthProfile {
    let b = BRUSHES[t.paint_brush.min(BRUSHES.len() - 1)];
    WidthProfile::Painterly { bristles: b.1, jitter: b.2, seed, opts: paint_opts(t) }
}

/// The selected strokes take the brush settings (with nothing selected they are the defaults).
pub(crate) fn paint_apply(app: &mut AnyVectorApp) {
    if !painterly_now(app) {
        return;
    }
    let t = app.settings.topts.clone();
    edit_look(app, "Painterly Brush", |o| {
        if let Some(WidthProfile::Painterly { seed, .. }) = &o.style.outline.profile {
            o.style.outline.profile = Some(painterly_profile(&t, *seed));
        }
    });
}

/// Choose a brush style: it becomes the first of the recent ones and goes to the selection.
pub(crate) fn choose_brush(app: &mut AnyVectorApp, b: usize) {
    let t = &mut app.settings.topts;
    t.paint_brush = b;
    t.paint_recent.retain(|x| *x != b);
    t.paint_recent.insert(0, b);
    t.paint_recent.truncate(3);
    let t = app.settings.topts.clone();
    if app.has_selection() {
        let seed = (app.time() * 1000.0) as u32;
        edit_look(app, "Painterly Brush", |o| {
            if o.is_container() {
                return;
            }
            let seed = match &o.style.outline.profile {
                Some(WidthProfile::Painterly { seed, .. }) => *seed,
                _ => seed,
            };
            o.style.outline.profile = Some(painterly_profile(&t, seed));
            if o.style.outline.color.is_none() {
                o.style.outline.color = Some(Color::BLACK);
            }
            o.style.outline.width = o.style.outline.width.max(7.2);
        });
    }
}

/// The variable outline of the first selected object: nodes and "scale with stroke".
fn vo_now(app: &AnyVectorApp) -> Option<(Vec<VarWidth>, bool)> {
    first_look(app, |o| if let Some(WidthProfile::Variable { nodes, scale }) = &o.style.outline.profile { Some((nodes.clone(), *scale)) } else { None }).flatten()
}

fn edit_vo(app: &mut AnyVectorApp, label: &str, mut f: impl FnMut(&mut Vec<VarWidth>, &mut bool)) {
    let dflt = app.ts.default_outline.width.max(0.5);
    edit_look(app, label, |o| {
        if o.is_container() {
            return;
        }
        let w = o.style.outline.width.max(dflt) / 2.0;
        let (mut nodes, mut scale) = match &o.style.outline.profile {
            Some(WidthProfile::Variable { nodes, scale }) => (nodes.clone(), *scale),
            _ => (vec![VarWidth { t: 0.0, side1: w, side2: w }, VarWidth { t: 1.0, side1: w, side2: w }], false),
        };
        f(&mut nodes, &mut scale);
        nodes.sort_by(|a, b| a.t.total_cmp(&b.t));
        o.style.outline.profile = Some(WidthProfile::Variable { nodes, scale });
        if o.style.outline.color.is_none() {
            o.style.outline.color = Some(Color::BLACK);
        }
    });
}

/// Rows of check boxes in a drop-down panel.
fn checks(ui: &mut Ui, names: &[&str], vals: &mut [bool]) -> bool {
    let mut ch = false;
    for (n, v) in names.iter().zip(vals.iter_mut()) {
        ch |= ui.checkbox(v, *n).changed();
    }
    ch
}

/// The name of a selected list entry.
fn preset_names(app: &AnyVectorApp, effect: &str) -> Vec<String> {
    to(app).presets.get(effect).map(|v| v.iter().map(|p| p.0.clone()).collect()).unwrap_or_default()
}

/// The effect of the selection as JSON, for a preset.
fn effect_json(app: &AnyVectorApp, effect: &str) -> Option<String> {
    let v = match effect {
        "Blend" => {
            let b = blend_now(app)?;
            serde_json::json!({ "steps": b.steps, "rotation": b.rotation, "acceleration": b.acceleration, "color_dir": b.color_dir, "looped": b.looped, "color_accel": b.color_accel, "link_accel": b.link_accel, "size_accel": b.size_accel })
        }
        "Contour" => serde_json::to_value(first(app, |o| o.effects.contour.clone()).flatten()?).ok()?,
        "Distortion" => serde_json::to_value(first(app, |o| o.effects.distort.clone()).flatten()?).ok()?,
        "Drop Shadow" => serde_json::to_value(first(app, |o| o.effects.drop_shadow.clone()).flatten()?).ok()?,
        "Envelope" => serde_json::to_value(first(app, |o| o.effects.envelope.clone()).flatten()?).ok()?,
        "Extrude" => serde_json::to_value(first(app, |o| o.effects.extrude.clone()).flatten()?).ok()?,
        _ => return None,
    };
    Some(v.to_string())
}

/// Apply a preset to the selection.
fn apply_preset(app: &mut AnyVectorApp, effect: &str, json: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return };
    match effect {
        "Blend" => {
            let g = |k: &str| v.get(k).and_then(|x| x.as_f64());
            let gb = |k: &str| v.get(k).and_then(|x| x.as_bool());
            edit_blend(app, |b| {
                if let Some(s) = g("steps") {
                    b.steps = s as u32;
                }
                b.rotation = g("rotation").unwrap_or(b.rotation);
                b.acceleration = g("acceleration").unwrap_or(b.acceleration);
                b.color_dir = g("color_dir").map(|x| x as u8).unwrap_or(b.color_dir);
                b.looped = gb("looped").unwrap_or(b.looped);
                b.color_accel = g("color_accel").unwrap_or(b.color_accel);
                b.link_accel = gb("link_accel").unwrap_or(b.link_accel);
                b.size_accel = gb("size_accel").unwrap_or(b.size_accel);
            });
        }
        "Contour" => {
            if let Ok(e) = serde_json::from_value::<vector_core::object::ContourEffect>(v) {
                crate::contour::put(app, e);
            }
        }
        "Distortion" => {
            if let Ok(e) = serde_json::from_value::<vector_core::object::DistortEffect>(v) {
                edit_sel(app, "Distortion", |o| o.effects.distort = Some(e.clone()));
            }
        }
        "Drop Shadow" => {
            if let Ok(e) = serde_json::from_value::<vector_core::object::DropShadow>(v) {
                edit_sel(app, "Drop Shadow", |o| o.effects.drop_shadow = Some(e.clone()));
            }
        }
        "Envelope" => {
            if let Ok(e) = serde_json::from_value::<vector_core::object::EnvelopeEffect>(v) {
                edit_sel(app, "Envelope", |o| o.effects.envelope = Some(e.clone()));
            }
        }
        "Extrude" => {
            if let Ok(e) = serde_json::from_value::<vector_core::object::ExtrudeEffect>(v) {
                edit_sel(app, "Extrude", |o| extrude::put(o, &e));
            }
        }
        _ => {}
    }
}

/// Bake the envelope and distortion of the selection into its curves (Add New).
fn bake_warps(app: &mut AnyVectorApp, label: &str, fresh_envelope: bool) {
    let t = to(app);
    let fresh = fresh_envelope.then(|| vector_core::object::EnvelopeEffect { mode: t.env_mode, mapping: t.env_mapping, keep_lines: t.env_keep_lines, ..Default::default() });
    bake_warps_with(app, label, fresh);
}

/// Bake the envelopes and distortions of the selection into its curves, then give them `fresh`
/// (Add New: a new envelope over the warped shapes).
pub(crate) fn bake_warps_with(app: &mut AnyVectorApp, label: &str, fresh: Option<vector_core::object::EnvelopeEffect>) {
    let Some(d) = app.doc_mut() else { return };
    let sel = d.selection.clone();
    d.modify(label, |doc, s| {
        // a PowerClip's warps are its frame's (#188)
        let clips: Vec<_> = sel.iter().map(|id| (doc.frame_or_self(*id), *id)).collect();
        let sel: Vec<_> = clips.iter().map(|c| c.0).collect();
        let others: Vec<_> = sel.iter().copied().filter(|id| doc.find(*id).is_some_and(|o| !matches!(o.kind, ObjKind::Path(_)) && !o.is_container())).collect();
        let mut ids: Vec<_> = sel.iter().copied().filter(|id| !others.contains(id)).collect();
        // text and shapes become curves, with their warps
        ids.extend(vector_core::ops::convert_to_curves(doc, &others));
        for id in &ids {
            let Some(o) = doc.find_mut(*id) else { continue };
            if !matches!(o.kind, ObjKind::Path(_)) {
                continue;
            }
            o.become_curve(vector_core::path::NodePath::from_bez(&o.world_path()));
            o.effects.envelope = fresh.clone();
        }
        *s = ids.iter().map(|id| clips.iter().find(|c| c.0 == *id).map_or(*id, |c| c.1)).collect();
    });
}

// ----------------------------------------------------------------------------- buttons

/// (enabled, checked) of a button of [`OPTIONS`].
pub fn option_state(app: &AnyVectorApp, key: &str) -> Option<(bool, bool)> {
    let doc = app.has_doc();
    let sel = app.has_selection();
    let t = to(app);
    let ts = &app.ts;
    Some(match key {
        "4dcf2a37" | "a8a6c42d" | "520dedcb" | "7d6556d8" => (sel, false),
        "8df3657e" => (sel && mesh_now(app).is_some(), false),
        "dd5af8cb" => (blend_now(app).is_some(), false),
        "9d709208" | "2f4417e9" | "516ee2d0" | "8be5f02d" | "07dc3eca" | "e7012f38" => (sel, false),
        "12ef2b30" => match anchor_now(app) {
            Some((_, _, a)) => (true, a.dir.is_some()),
            None => (false, false),
        },
        "ffa07044" => (doc, t.anchor_relative),
        "6fbe5a1c" => match anchor_now(app) {
            Some((_, _, a)) => (true, a.auto),
            None => (false, false),
        },
        "d739a433" => (anchor_now(app).is_some(), false),
        "9ac3d12d" => (doc, dim_flag(app, |d| d.dynamic, |t| t.dim_dynamic)),
        "72e20c99" => (doc, dim_flag(app, |d| d.leading_zero, |t| t.dim_leading_zero)),
        "53df355a" => (doc, dim_flag(app, |d| d.show_units, |t| t.dim_units)),
        "5737196c" => (doc, t.dim_successive),
        "c8a1a53c" | "28d8568e" | "d7b7eba5" | "5f2ea512" | "6e74de04" | "afa15323" => dim_text_state(app, key),
        "b89fd3c3" | "1177541a" | "a13276b2" => (doc, t.line2_mode == line2_of(key)),
        "695f2c4e" => (doc, !app.settings.hide_bbox_curve_tools),
        "d72f48f9" => (doc, ts.parallel_drawing),
        "0f9000b8" | "6991a64b" | "54781c4f" => {
            let i = ["0f9000b8", "6991a64b", "54781c4f"].iter().position(|k| *k == key).unwrap_or(0);
            match t.paint_recent.get(i) {
                Some(b) => (doc, *b == t.paint_brush),
                None => (false, false),
            }
        }
        "ad2026b7" => (painterly_now(app), false),
        "e6b9553c" => (doc, t.paint_glow),
        "e07ed7aa" => (doc, false),
        "3cf4519b" => (doc, t.paint_taper),
        "591470d1" => (doc, t.media_scale),
        "da9516db" => (doc, !t.repel),
        "d2b16417" => (doc, t.repel),
        "6a9ff0d4" => (doc, t.pen_pressure),
        "c8cbb8c3" => (doc, t.smear_smooth),
        "c74410b3" => (doc, !t.smear_smooth),
        "905a5d79" => (doc, t.twirl_ccw),
        "8170e2ce" => (doc, !t.twirl_ccw),
        "0716be92" | "f4a6d423" | "caa6fb02" | "91bc026d" => match first(app, |o| o.effects.block_shadow.clone()).flatten() {
            Some(b) => (true, match key {
                "0716be92" => b.from_outline,
                "f4a6d423" => b.overprint,
                "caa6fb02" => b.remove_holes,
                _ => b.simplify,
            }),
            None => (false, false),
        },
        "cd8011f9" => (app.doc().is_some_and(|d| d.node_sel.len() >= 2), false),
        "96e26694" => (doc, t.reflect_h),
        "b7a07a56" => (doc, t.reflect_v),
        "f653f718" => (doc, ts.node_mode == 1),
        "762d3d22" => (doc, ts.node_mode == 2),
        "87af8609" => (doc, t.eraser_use_bearing),
        "17b8a041" => (doc, t.eraser_pressure),
        "799af3d5" => (doc, t.eraser_use_tilt),
        "e4881124" | "91b34c56" | "7af2080a" => (doc, t.eye_area == eye_area_of(key)),
        "49516a0d" => (doc, !ts.eye_apply && !ts.desktop_pick),
        "09370f0c" => (ts.eyedrop_color.is_some(), ts.eye_apply),
        "ec86b718" => (doc, ts.desktop_pick),
        "993000fd" => (doc, !ts.attr_apply),
        "b050ff73" => (ts.eyedrop_attrs.is_some(), ts.attr_apply),
        "621c73ce" | "941a3a41" | "eb1f9491" | "143b0858" => (doc, t.ft_mode == ft_of(key)),
        "a23d2963" => (doc, t.ft_duplicate),
        "e8e55f3d" => (doc, t.ft_relative),
        "be22c363" | "405eb330" | "433e9a79" => match blend_now(app) {
            Some(b) => (true, b.color_dir == blend_dir_of(key)),
            None => (false, false),
        },
        "d8caba2e" => match blend_now(app) {
            Some(b) => (b.rotation.abs() > 1e-9, b.looped),
            None => (false, false),
        },
        "e4fe39f3" => match blend_now(app) {
            Some(b) => (true, b.size_accel),
            None => (false, false),
        },
        "f5850e03" | "039d2244" | "3e302f0f" | "0493af63" | "25dee1f9" | "985b6bd9" => {
            let e = PRESET_LISTS.iter().find(|p| p.1 == key).map(|p| p.3).unwrap_or("");
            (effect_json(app, e).is_some(), false)
        }
        "5ead1328" | "1defdf14" | "f297c456" | "8177b259" | "2126303d" | "813375b7" => {
            let e = PRESET_LISTS.iter().find(|p| p.2 == key).map(|p| p.3).unwrap_or("");
            (t.preset_sel.get(e).is_some_and(|n| preset_names(app, e).contains(n)), false)
        }
        "c0fb7201" | "bf2f69e7" => (has(app, |o| o.effects.distort.as_ref().map(|_| ())), false),
        "8a02e4ac" | "f0882029" | "c0520835" | "b1152b40" => (doc, env_mode(app) == env_mode_of(key)),
        "aa101484" => (doc, first(app, |o| o.effects.envelope.as_ref().map(|e| e.keep_lines)).flatten().unwrap_or(t.env_keep_lines)),
        "859d5c48" => (has(app, |o| o.effects.envelope.as_ref().map(|_| ())), false),
        "d14ebd33" => match first(app, |o| o.effects.extrude.as_ref().map(|e| e.vp_page)).flatten() {
            Some(p) => (true, p),
            None => (false, false),
        },
        "7013fef8" | "31b56c69" => (mesh_now(app).is_some(), false),
        "beda156f" => match mesh_now(app) {
            Some(m) => (true, m.smooth),
            None => (false, false),
        },
        "0ec919ce" | "49267e28" | "b1d188ac" => (doc, t.knife_mode == knife_of(key)),
        "bae02747" => (doc, t.knife_auto_close),
        "1c5d5247" => (doc, t.ls_single),
        "814120d3" => (doc, t.ls_include),
        "2b0b75b5" => (doc, t.ls_preview),
        "e13098e3" => (doc, t.pen_auto_add),
        "8773b075" => (doc, t.pen_preview),
        "ed44512a" => (doc, t.polyline_auto_close),
        "1278ed91" => (doc, t.rough_pressure),
        "9c039679" => (doc, t.rough_use_tilt),
        "eb67029a" => (doc, t.smudge_pressure),
        "efea1ec5" => (doc, t.smudge_use_bearing),
        "180274ad" => (doc, t.smudge_use_tilt),
        "0e5a0244" | "e5b22e08" => {
            let tx = crate::dialogs::text::first_text(app);
            (doc, tx.list.as_ref().is_some_and(|l| l.numbers == (key == "e5b22e08")))
        }
        "f996f05e" => (doc, crate::dialogs::text::first_text(app).drop_cap.is_some()),
        "d7afe122" => (doc, false),
        "fa5e0a3e" => (doc && crate::dialogs::text::first_text(app).left_indent > 0.0, false),
        "4f15d07d" => (doc, t.text_opentype),
        "6069680e" => (doc, false),
        "410969c8" => (sel, false),
        "fcad64a5" => (vo_now(app).is_some_and(|(n, _)| app.ts.vo_node.is_some_and(|i| i < n.len()) && n.len() > 1), false),
        "561f2871" => (doc, t.vo_lock),
        "30f94993" => (doc, vo_now(app).map(|v| v.1).unwrap_or(t.vo_scale)),
        "301bf683" => (vo_now(app).is_some(), false),
        "18e49d94" => (doc, ts.impact_inner.is_some()),
        "2e8ffd82" => (doc, ts.impact_outer.is_some()),
        "b966bf66" => (doc, t.impact_width_random),
        "edcd7436" => (doc, t.impact_spacing_random),
        _ => return crate::blendpath::option_state(app, key),
    })
}

fn line2_of(key: &str) -> u8 {
    match key {
        "1177541a" => 1,
        "a13276b2" => 2,
        _ => 0,
    }
}

fn eye_area_of(key: &str) -> u8 {
    match key {
        "91b34c56" => 1,
        "7af2080a" => 2,
        _ => 0,
    }
}

fn ft_of(key: &str) -> u8 {
    match key {
        "621c73ce" => 0,
        "941a3a41" => 1,
        "143b0858" => 3,
        _ => 2,
    }
}

fn blend_dir_of(key: &str) -> u8 {
    match key {
        "405eb330" => 1,
        "433e9a79" => 2,
        _ => 0,
    }
}

fn env_mode_of(key: &str) -> u8 {
    match key {
        "8a02e4ac" => 0,
        "f0882029" => 1,
        "c0520835" => 2,
        _ => 3,
    }
}

fn env_mode(app: &AnyVectorApp) -> u8 {
    first(app, |o| o.effects.envelope.as_ref().map(|e| e.mode)).flatten().unwrap_or(to(app).env_mode)
}

fn knife_of(key: &str) -> u8 {
    match key {
        "49267e28" => 1,
        "b1d188ac" => 2,
        _ => 0,
    }
}

/// Run a button of [`OPTIONS`].
pub fn press(app: &mut AnyVectorApp, key: &str) {
    if option_state(app, key).is_some_and(|(on, _)| !on) {
        return;
    }
    let t = &mut app.settings.topts;
    match key {
        "4dcf2a37" => copy_from(app, 8),
        "a8a6c42d" => copy_from(app, 9),
        "8df3657e" => copy_from(app, 11),
        "dd5af8cb" => copy_from(app, 2),
        "9d709208" => copy_from(app, 4),
        "2f4417e9" => copy_from(app, 7),
        "516ee2d0" => copy_from(app, 6),
        "8be5f02d" => copy_from(app, 0),
        "07dc3eca" => copy_from(app, 3),
        "e7012f38" => copy_from(app, 10),
        "520dedcb" => app.ts.pick_target = Some(PickTarget::EnvelopeFrom),
        "7d6556d8" => app.run(Cmd::ObjectProperties),
        "12ef2b30" => {
            if let Some((id, i, a)) = anchor_now(app) {
                let dir = if a.dir.is_some() { None } else { Some(0.0) };
                edit_anchors(app, "Anchor Direction", id, |v| v[i].dir = dir);
            }
        }
        "ffa07044" => t.anchor_relative = !t.anchor_relative,
        "6fbe5a1c" => {
            if let Some((id, i, a)) = anchor_now(app) {
                edit_anchors(app, "Auto Anchor", id, |v| v[i].auto = !a.auto);
            }
        }
        "d739a433" => {
            if let Some((id, i, _)) = anchor_now(app) {
                edit_anchors(app, "Delete Anchor", id, |v| {
                    v.remove(i);
                });
                app.ts.anchor_sel = None;
            }
        }
        "9ac3d12d" => {
            let v = !dim_flag(app, |d| d.dynamic, |t| t.dim_dynamic);
            set_dim(
                app,
                |d| {
                    d.dynamic = v;
                    // a static dimension keeps the value it shows now
                    d.text = if v { String::new() } else { vector_core::object::dimension_label(d).0 };
                },
                |t| t.dim_dynamic = v,
            );
        }
        "72e20c99" => {
            let v = !dim_flag(app, |d| d.leading_zero, |t| t.dim_leading_zero);
            set_dim(app, |d| d.leading_zero = v, |t| t.dim_leading_zero = v);
        }
        "53df355a" => {
            let v = !dim_flag(app, |d| d.show_units, |t| t.dim_units);
            set_dim(app, |d| d.show_units = v, |t| t.dim_units = v);
        }
        "5737196c" => t.dim_successive = !t.dim_successive,
        "c8a1a53c" | "28d8568e" | "d7b7eba5" | "5f2ea512" | "6e74de04" | "afa15323" => press_dim_text(app, key),
        "b89fd3c3" | "1177541a" | "a13276b2" => t.line2_mode = line2_of(key),
        "695f2c4e" => app.settings.hide_bbox_curve_tools = !app.settings.hide_bbox_curve_tools,
        "d72f48f9" => app.ts.parallel_drawing = !app.ts.parallel_drawing,
        "0f9000b8" | "6991a64b" | "54781c4f" => {
            let i = ["0f9000b8", "6991a64b", "54781c4f"].iter().position(|k| *k == key).unwrap_or(0);
            if let Some(b) = t.paint_recent.get(i).copied() {
                choose_brush(app, b);
            }
        }
        "ad2026b7" => edit_look(app, "Clear Brushstroke", |o| {
            if matches!(o.style.outline.profile, Some(WidthProfile::Painterly { .. })) {
                let c = o.style.outline.color;
                o.style.outline = vector_core::Outline::default();
                o.style.outline.color = c;
            }
        }),
        "e6b9553c" => {
            t.paint_glow = !t.paint_glow;
            paint_apply(app);
        }
        "e07ed7aa" => {
            let d = ToolOpts::default();
            t.paint_alpha = d.paint_alpha;
            t.paint_smoothing = d.paint_smoothing;
            t.paint_texture = d.paint_texture;
            t.paint_texture_strength = d.paint_texture_strength;
            t.paint_density = d.paint_density;
            t.paint_tilt = d.paint_tilt;
            t.paint_tilt_dir = d.paint_tilt_dir;
            t.paint_glow = d.paint_glow;
            t.paint_taper = d.paint_taper;
            paint_apply(app);
        }
        "3cf4519b" => {
            t.paint_taper = !t.paint_taper;
            paint_apply(app);
        }
        "591470d1" => {
            t.media_scale = !t.media_scale;
            let v = t.media_scale;
            if first_look(app, |o| o.style.outline.profile.is_some()).unwrap_or(false) {
                edit_look(app, "Scale Stroke With Object", |o| o.style.outline.scale_with_object = v);
            }
        }
        "da9516db" => t.repel = false,
        "d2b16417" => t.repel = true,
        "6a9ff0d4" => t.pen_pressure = !t.pen_pressure,
        "c8cbb8c3" => t.smear_smooth = true,
        "c74410b3" => t.smear_smooth = false,
        "905a5d79" => t.twirl_ccw = true,
        "8170e2ce" => t.twirl_ccw = false,
        "0716be92" | "f4a6d423" | "caa6fb02" | "91bc026d" => {
            let k = key.to_string();
            edit_sel(app, "Block Shadow", |o| {
                if let Some(b) = &mut o.effects.block_shadow {
                    match k.as_str() {
                        "0716be92" => b.from_outline = !b.from_outline,
                        "f4a6d423" => b.overprint = !b.overprint,
                        "caa6fb02" => b.remove_holes = !b.remove_holes,
                        _ => b.simplify = !b.simplify,
                    }
                }
            });
        }
        "cd8011f9" => app.dialogs.node_align = Some([true, true, false]),
        "96e26694" => t.reflect_h = !t.reflect_h,
        "b7a07a56" => t.reflect_v = !t.reflect_v,
        "f653f718" => app.ts.node_mode = if app.ts.node_mode == 1 { 0 } else { 1 },
        "762d3d22" => app.ts.node_mode = if app.ts.node_mode == 2 { 0 } else { 2 },
        "87af8609" => t.eraser_use_bearing = !t.eraser_use_bearing,
        "17b8a041" => t.eraser_pressure = !t.eraser_pressure,
        "799af3d5" => t.eraser_use_tilt = !t.eraser_use_tilt,
        "e4881124" | "91b34c56" | "7af2080a" => t.eye_area = eye_area_of(key),
        "49516a0d" => {
            app.ts.eye_apply = false;
            app.ts.desktop_pick = false;
        }
        "09370f0c" => {
            app.ts.eye_apply = true;
            app.ts.desktop_pick = false;
        }
        "ec86b718" => {
            app.ts.desktop_pick = !app.ts.desktop_pick;
            app.ts.eye_apply = false;
        }
        "993000fd" => app.ts.attr_apply = false,
        "b050ff73" => app.ts.attr_apply = true,
        "621c73ce" | "941a3a41" | "eb1f9491" | "143b0858" => t.ft_mode = ft_of(key),
        "a23d2963" => t.ft_duplicate = !t.ft_duplicate,
        "e8e55f3d" => t.ft_relative = !t.ft_relative,
        "be22c363" | "405eb330" | "433e9a79" => {
            let d = blend_dir_of(key);
            edit_blend(app, |b| b.color_dir = d);
        }
        "d8caba2e" => edit_blend(app, |b| b.looped = !b.looped),
        "e4fe39f3" => edit_blend(app, |b| b.size_accel = !b.size_accel),
        "f5850e03" | "039d2244" | "3e302f0f" | "0493af63" | "25dee1f9" | "985b6bd9" => {
            let Some(&(_, _, _, e)) = PRESET_LISTS.iter().find(|p| p.1 == key) else { return };
            let Some(json) = effect_json(app, e) else { return };
            let list = app.settings.topts.presets.entry(e.to_string()).or_default();
            let mut n = list.len() + 1;
            while list.iter().any(|p| p.0 == format!("Preset {n}")) {
                n += 1;
            }
            let name = format!("Preset {n}");
            list.push((name.clone(), json));
            app.settings.topts.preset_sel.insert(e.to_string(), name);
        }
        "5ead1328" | "1defdf14" | "f297c456" | "8177b259" | "2126303d" | "813375b7" => {
            let Some(&(_, _, _, e)) = PRESET_LISTS.iter().find(|p| p.2 == key) else { return };
            if let Some(name) = t.preset_sel.remove(e) {
                if let Some(list) = t.presets.get_mut(e) {
                    list.retain(|p| p.0 != name);
                }
            }
        }
        "c0fb7201" => edit_sel(app, "Center Distortion", |o| {
            if let Some(d) = &mut o.effects.distort {
                d.center = Point::new(0.5, 0.5);
            }
        }),
        "bf2f69e7" => bake_warps(app, "Add New Distortion", false),
        "8a02e4ac" | "f0882029" | "c0520835" | "b1152b40" => {
            let m = env_mode_of(key);
            t.env_mode = m;
            edit_sel(app, "Envelope", |o| {
                if let Some(e) = &mut o.effects.envelope {
                    e.mode = m;
                }
            });
        }
        "aa101484" => {
            let v = !option_state(app, key).map(|s| s.1).unwrap_or(false);
            app.settings.topts.env_keep_lines = v;
            edit_sel(app, "Envelope", |o| {
                if let Some(e) = &mut o.effects.envelope {
                    e.keep_lines = v;
                }
            });
        }
        "859d5c48" => bake_warps(app, "Add New Envelope", true),
        "d14ebd33" => edit_sel(app, "Extrude", |o| {
            if let Some(e) = &mut o.effects.extrude {
                e.vp_page = !e.vp_page;
            }
        }),
        "7013fef8" => {
            let Some(m) = mesh_now(app) else { return };
            let (u, v) = match app.ts.table_cell {
                Some((r, c)) => ((c as f64 + 0.5) / m.cols.max(1) as f64, (r as f64 + 0.5) / m.rows.max(1) as f64),
                None => (0.5, 0.5),
            };
            edit_mesh(app, "Add Intersection", |m, _| m.add_intersection(u, v));
            app.ts.table_cell = None;
        }
        "31b56c69" => {
            // the next click samples the color for the selected nodes
            app.ts.eye_apply = false;
            app.ts.desktop_pick = false;
            app.ts.mesh_sample = true;
        }
        "beda156f" => edit_mesh(app, "Smooth Mesh Color", |m, _| m.smooth = !m.smooth),
        "0ec919ce" | "49267e28" | "b1d188ac" => {
            t.knife_mode = knife_of(key);
            app.ts.stage.clear();
        }
        "bae02747" => t.knife_auto_close = !t.knife_auto_close,
        "1c5d5247" => t.ls_single = !t.ls_single,
        "814120d3" => t.ls_include = !t.ls_include,
        "2b0b75b5" => t.ls_preview = !t.ls_preview,
        "e13098e3" => t.pen_auto_add = !t.pen_auto_add,
        "8773b075" => t.pen_preview = !t.pen_preview,
        "ed44512a" => t.polyline_auto_close = !t.polyline_auto_close,
        "1278ed91" => t.rough_pressure = !t.rough_pressure,
        "9c039679" => t.rough_use_tilt = !t.rough_use_tilt,
        "eb67029a" => t.smudge_pressure = !t.smudge_pressure,
        "efea1ec5" => t.smudge_use_bearing = !t.smudge_use_bearing,
        "180274ad" => t.smudge_use_tilt = !t.smudge_use_tilt,
        "0e5a0244" | "e5b22e08" => {
            let numbers = key == "e5b22e08";
            let on = option_state(app, key).map(|s| s.1).unwrap_or(false);
            crate::dialogs::text::modify_texts(app, if numbers { "Numbers" } else { "Bullets" }, true, move |tx| {
                tx.list = if on {
                    None
                } else {
                    Some(vector_core::text::ListFormat { numbers, ..tx.list.clone().unwrap_or_default() })
                };
            });
        }
        "f996f05e" => crate::dialogs::text::toggle_para(app, "Drop Cap", |t| t.drop_cap.is_some(), |t, v| t.drop_cap = v.then(Default::default)),
        "d7afe122" | "fa5e0a3e" => {
            // one tab stop (half an inch) per step
            let step = if key == "d7afe122" { 36.0 } else { -36.0 };
            crate::dialogs::text::modify_texts(app, if step > 0.0 { "Increase Indent" } else { "Decrease Indent" }, true, move |tx| {
                tx.clear_paragraph_styles();
                let first_rel = tx.first_indent - tx.left_indent;
                tx.left_indent = (tx.left_indent + step).max(0.0);
                tx.first_indent = (tx.left_indent + first_rel).max(0.0);
            });
        }
        "4f15d07d" => t.text_opentype = !t.text_opentype,
        "6069680e" => {
            if let Some(d) = app.doc_mut() {
                let r = if d.doc.settings.multipage_view && d.doc.pages.len() > 1 {
                    crate::canvas::page_offsets(&d.doc, d.page).into_iter().map(|(i, dv)| d.doc.pages[i].rect() + dv).reduce(|a, b| a.union(b))
                } else {
                    Some(d.doc.pages[d.page].rect())
                };
                if let Some(r) = r {
                    d.zoom_to_rect(r, 24.0);
                }
            }
        }
        "410969c8" => {
            let sel = app.ts.vo_node;
            let mut added = None;
            let now = vo_now(app);
            edit_vo(app, "Add Variable Node", |nodes, _| {
                let at = match sel.filter(|i| *i + 1 < nodes.len()) {
                    Some(i) => (nodes[i].t + nodes[i + 1].t) / 2.0,
                    None => 0.5,
                };
                let (a, b) = vector_core::style::var_width_at(nodes, at);
                nodes.push(VarWidth { t: at, side1: a, side2: b });
                added = Some(at);
            });
            let _ = now;
            if let Some(at) = added {
                app.ts.vo_node = vo_now(app).and_then(|(n, _)| n.iter().position(|w| (w.t - at).abs() < 1e-9));
            }
        }
        "fcad64a5" => {
            if let Some(i) = app.ts.vo_node {
                edit_vo(app, "Delete Variable Node", |nodes, _| {
                    if i < nodes.len() && nodes.len() > 1 {
                        nodes.remove(i);
                    }
                });
                app.ts.vo_node = None;
            }
        }
        "561f2871" => t.vo_lock = !t.vo_lock,
        "30f94993" => {
            let v = !option_state(app, key).map(|s| s.1).unwrap_or(false);
            app.settings.topts.vo_scale = v;
            if vo_now(app).is_some() {
                edit_vo(app, "Scale Variable Outline", |_, s| *s = v);
            }
        }
        "301bf683" => {
            edit_look(app, "Clear Nodes", |o| {
                if matches!(o.style.outline.profile, Some(WidthProfile::Variable { .. })) {
                    o.style.outline.profile = None;
                }
            });
            app.ts.vo_node = None;
        }
        "18e49d94" | "2e8ffd82" => {
            // Select inner / outer boundary: click a reference object; pressed again, it is removed
            let outer = key == "2e8ffd82";
            let set = if outer { app.ts.impact_outer.is_some() } else { app.ts.impact_inner.is_some() };
            if set {
                if outer {
                    app.ts.impact_outer = None;
                } else {
                    app.ts.impact_inner = None;
                }
                crate::tools::regen_impacts(app);
            } else {
                app.ts.pick_target = Some(PickTarget::ImpactBoundary { outer });
            }
        }
        "b966bf66" => {
            t.impact_width_random = !t.impact_width_random;
            crate::tools::regen_impacts(app);
        }
        "edcd7436" => {
            t.impact_spacing_random = !t.impact_spacing_random;
            crate::tools::regen_impacts(app);
        }
        _ => crate::blendpath::press(app, key),
    }
}

// ----------------------------------------------------------------------------- fields

/// Draw the field `it` if it is one of the tools' options handled here.
/// The Impact settings that shape an impact effect.
fn impact_key(t: &ToolOpts) -> String {
    format!(
        "{:?}",
        (t.impact_parallel, t.impact_angle, t.impact_ends, t.impact_width, t.impact_width_steps, t.impact_spacing, t.impact_spacing_steps, t.impact_style, t.impact_widest)
    )
}

pub fn control(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item, k: &str) -> bool {
    // changing an Impact setting changes the selected impact effects
    let impact = matches!(k, "35685e5e" | "8a900699" | "e47e1286" | "ad96f380" | "365e0804" | "540626c7" | "7d6faf67" | "cdde1036" | "2a3b278d");
    let before = impact.then(|| impact_key(to(app)));
    let r = control_inner(app, ui, it, k);
    if let Some(b) = before {
        if impact_key(to(app)) != b {
            crate::tools::regen_impacts(app);
        }
    }
    r
}

fn control_inner(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item, k: &str) -> bool {
    let doc = app.has_doc();
    let id = pid(ui, k);
    match k {
        // ---- anchors
        "9d345dc4" => {
            let cur = anchor_now(app).and_then(|(oid, _, a)| {
                let o = app.doc()?.doc.find(oid)?;
                let b = app.doc()?.doc.own_bounds(o);
                let abs = Point::new(b.x0 + a.pos.x * b.width(), b.y0 + a.pos.y * b.height());
                Some((oid, b, abs))
            });
            let rel = to(app).anchor_relative;
            let shown = cur.map(|(_, b, p)| if rel { (p.x - b.x0, p.y - b.y0) } else { (p.x, p.y) });
            let f = len(app);
            let r = fields::stacked(app, ui, id, [Lead::Text("X:"), Lead::Text("Y:")], [shown.map(|s| s.0), shown.map(|s| s.1)], f, 84.0, "", true, true, cur.is_some(), &tip(it));
            if let (Some((oid, b, p)), Some(i)) = (cur, app.ts.anchor_sel.map(|s| s.1)) {
                if r[0].is_some() || r[1].is_some() {
                    let off = if rel { Vec2::new(b.x0, b.y0) } else { Vec2::ZERO };
                    let x = r[0].map(|x| x + off.x).unwrap_or(p.x);
                    let y = r[1].map(|y| y + off.y).unwrap_or(p.y);
                    let n = Point::new(((x - b.x0) / b.width().max(1e-9)).clamp(0.0, 1.0), ((y - b.y0) / b.height().max(1e-9)).clamp(0.0, 1.0));
                    edit_anchors(app, "Anchor Position", oid, |v| v[i].pos = n);
                }
            }
        }
        "6b86e355" => {
            let cur = anchor_now(app);
            let dir = cur.and_then(|(_, _, a)| a.dir);
            if let Some(v) = fields::spin(app, ui, id, lead(it), dir, Fmt::Num(1, ""), 52.0, "°", dir.is_some(), &tip(it)) {
                if let Some((oid, i, _)) = cur {
                    edit_anchors(app, "Anchor Direction", oid, |a| a[i].dir = Some(v.rem_euclid(360.0)));
                }
            }
        }
        // ---- tables
        "b7c1aca1" | "1f383fbe" => table_color(app, ui, it, k),
        "5883d274" => table_options(app, ui, it),
        "eb2134da" => table_margins(app, ui, it),
        "6d3cf7ea" => table_cell_size(app, ui, it),
        // ---- wrap paragraph text
        "9b52bd8f" => wrap_text(app, ui, it),
        // ---- dimensions and callouts
        "6eba5c50" => dim_arrow(app, ui, it),
        "72d3b72d" => dim_ext(app, ui, it),
        "db306895" => {
            let cur = dimension_now(app).map(|d| d.callout_gap).unwrap_or(to(app).callout_gap);
            let f = len(app);
            if let Some(v) = fields::spin(app, ui, id, lead(it), Some(cur), f, 64.0, "", doc, &tip(it)) {
                let v = v.max(0.0);
                set_dim(app, |d| d.callout_gap = v, |t| t.callout_gap = v);
            }
        }
        "c9982239" => {
            let names = ["None", "Rectangle", "Rounded Rectangle", "Ellipse"];
            let cur = dimension_now(app).map(|d| d.callout_shape).unwrap_or(to(app).callout_shape).min(3) as usize;
            let mut pick = None;
            fields::combo(app, ui, Lead::None, names[cur], (110.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i as u8);
                    }
                }
            });
            if let Some(s) = pick {
                set_dim(app, |d| d.callout_shape = s, |t| t.callout_shape = s);
            }
        }
        // ---- Painterly Brush
        "672cb125" => brush_picker(app, ui, it),
        "ca748523" => {
            let cur = to(app).paint_texture.min(TEXTURES.len() - 1);
            let mut pick = None;
            fields::combo(app, ui, lead(it), TEXTURES[cur], (96.0, TEXTURES), doc, &tip(it), |_, ui| {
                for (i, n) in TEXTURES.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i);
                    }
                }
            });
            if let Some(i) = pick {
                app.settings.topts.paint_texture = i;
                paint_apply(app);
            }
        }
        "bbe8471f" | "a5e133f7" | "2c264945" | "2084ef56" => {
            let t = to(app);
            let v = match k {
                "bbe8471f" => t.paint_alpha,
                "a5e133f7" => t.paint_smoothing,
                "2c264945" => t.paint_density,
                _ => t.paint_texture_strength,
            };
            if let Some(n) = fields::slider(app, ui, id, lead(it), Some(v), 0.0..=100.0, Fmt::Num(0, ""), 36.0, doc, &tip(it)) {
                let n = n.clamp(0.0, 100.0);
                let t = &mut app.settings.topts;
                match k {
                    "bbe8471f" => t.paint_alpha = n,
                    "a5e133f7" => t.paint_smoothing = n,
                    "2c264945" => t.paint_density = n,
                    _ => t.paint_texture_strength = n,
                }
                paint_apply(app);
            }
        }
        "1c85502b" | "8d8a2f77" => {
            let tilt = k == "1c85502b";
            let v = if tilt { to(app).paint_tilt } else { to(app).paint_tilt_dir };
            if let Some(n) = fields::spin(app, ui, id, lead(it), Some(v), Fmt::Num(0, ""), 44.0, "°", doc, &tip(it)) {
                if tilt {
                    app.settings.topts.paint_tilt = n.clamp(0.0, 90.0);
                } else {
                    app.settings.topts.paint_tilt_dir = n.rem_euclid(360.0);
                }
                paint_apply(app);
            }
        }
        // ---- block shadow
        "30fd10d9" => {
            let cur = first(app, |o| o.effects.block_shadow.as_ref().map(|b| b.expand)).flatten();
            let f = len(app);
            if let Some(v) = fields::spin(app, ui, id, lead(it), cur, f, 64.0, "", cur.is_some(), &tip(it)) {
                edit_sel(app, "Block Shadow", |o| {
                    if let Some(b) = &mut o.effects.block_shadow {
                        b.expand = v;
                    }
                });
            }
        }
        // ---- crop
        "5dfd4084" => {
            let on = app.ts.crop_rect.is_some();
            if let Some(v) = fields::spin(app, ui, id, lead(it), on.then_some(app.ts.crop_angle), Fmt::Num(1, ""), 52.0, "°", on, &tip(it)) {
                app.ts.crop_angle = v.rem_euclid(360.0);
            }
        }
        // ---- curve smoothness: the Shape tool's nodes, the mesh's colors
        "ab57ee60" => {
            if app.tool == ToolId::MeshFill {
                let cur = mesh_now(app).map(|m| m.smoothness);
                if let Some(v) = fields::slider(app, ui, id, lead(it), cur, 0.0..=100.0, Fmt::Num(0, ""), 36.0, cur.is_some(), &tip(it)) {
                    let v = v.clamp(0.0, 100.0);
                    edit_mesh(app, "Curve Smoothness", |m, _| m.smoothness = v);
                }
            } else {
                let on = app.doc().is_some_and(|d| !d.node_sel.is_empty());
                if let Some(v) = fields::slider(app, ui, id, lead(it), Some(0.0), 0.0..=100.0, Fmt::Num(0, ""), 36.0, on, &tip(it)) {
                    smooth_nodes(app, v.clamp(0.0, 100.0));
                }
            }
        }
        // ---- eraser and virtual segment delete
        "448f5741" => fields::caption(ui, "Shape:", doc),
        "b2dbff1e" | "86b4c68c" => {
            let tilt = k == "b2dbff1e";
            let t = to(app);
            let (v, on) = if tilt { (t.eraser_tilt, t.eraser_use_tilt) } else { (t.eraser_bearing, t.eraser_use_bearing) };
            if let Some(n) = fields::spin(app, ui, id, lead(it), Some(v), Fmt::Num(0, ""), 44.0, "°", doc && on, &tip(it)) {
                if tilt {
                    app.settings.topts.eraser_tilt = n.clamp(0.0, 90.0);
                } else {
                    app.settings.topts.eraser_bearing = n.rem_euclid(360.0);
                }
            }
        }
        // ---- eyedroppers
        "838eac73" | "90637942" | "26e103b1" => eye_lists(app, ui, it, k),
        "19ccee03" => {
            let c = app.ts.eyedrop_color;
            if let Some(n) = fields::color_combo(ui, id, c, 44.0, doc, &tip(it)) {
                app.ts.eyedrop_color = n;
                if n.is_some() {
                    app.ts.eye_apply = true;
                }
            }
        }
        // ---- free transform
        "2c76d582" => {
            let bb = app.doc().and_then(|d| d.selection_bounds());
            let c = app.ts.ft_center.or(bb.map(|b| b.center()));
            let f = len(app);
            let r = fields::stacked(app, ui, id, [Lead::Icon("rotate"), Lead::Icon("rotate")], [c.map(|c| c.x), c.map(|c| c.y)], f, 72.0, "", true, true, bb.is_some(), &tip(it));
            if let Some(c) = c {
                if r[0].is_some() || r[1].is_some() {
                    app.ts.ft_center = Some(Point::new(r[0].unwrap_or(c.x), r[1].unwrap_or(c.y)));
                }
            }
        }
        "60b5ba7a" => {
            let on = app.has_selection();
            let r = fields::stacked(app, ui, id, [Lead::Icon("skew"), Lead::Icon("skew")], [on.then_some(0.0), on.then_some(0.0)], Fmt::Num(1, ""), 52.0, "°", false, true, on, &tip(it));
            let (h, v) = (r[0].unwrap_or(0.0), r[1].unwrap_or(0.0));
            if on && (h.abs() > 1e-9 || v.abs() > 1e-9) {
                if let Some(bb) = app.doc().and_then(|d| d.selection_bounds()) {
                    let c = app.ts.ft_center.unwrap_or(bb.center());
                    let m = Affine::translate(c.to_vec2()) * Affine::skew((-h.clamp(-89.0, 89.0)).to_radians().tan(), (-v.clamp(-89.0, 89.0)).to_radians().tan()) * Affine::translate(-c.to_vec2());
                    transform_sel(app, "Skew", m);
                }
            }
        }
        // ---- blend and contour accelerations
        "6bd0d576" => {
            let Some(b) = blend_now(app) else {
                fields::empty(app, ui, it);
                return true;
            };
            let mut out = None;
            fields::panel(app, ui, lead(it), "", 16.0, true, &tip(it), |_, ui| {
                let (mut a, mut c, mut link) = (b.acceleration, b.color_accel, b.link_accel);
                ui.label("Object acceleration");
                let ra = ui.add(egui::Slider::new(&mut a, -100.0..=100.0).show_value(true));
                ui.label("Color acceleration");
                let rc = ui.add_enabled(!link, egui::Slider::new(&mut c, -100.0..=100.0).show_value(true));
                let rl = ui.checkbox(&mut link, "Link accelerations");
                if ra.changed() || rc.changed() || rl.changed() {
                    out = Some((a, if link { a } else { c }, link));
                }
            });
            if let Some((a, c, l)) = out {
                edit_blend(app, |b| {
                    b.acceleration = a;
                    b.color_accel = c;
                    b.link_accel = l;
                });
            }
        }
        "ed6034a4" => {
            let cc = crate::contour::shown(app);
            let on = app.has_doc();
            let mut out = None;
            fields::panel(app, ui, lead(it), "", 16.0, on, &tip(it), |_, ui| {
                let (mut a, mut c, mut link) = (cc.accel, cc.color_accel, cc.link_accel);
                ui.label("Object acceleration");
                let ra = ui.add(egui::Slider::new(&mut a, -100.0..=100.0).show_value(true));
                ui.label("Color acceleration");
                let rc = ui.add_enabled(!link, egui::Slider::new(&mut c, -100.0..=100.0).show_value(true));
                let rl = ui.checkbox(&mut link, "Link accelerations");
                if ra.changed() || rc.changed() || rl.changed() {
                    out = Some((a, if link { a } else { c }, link));
                }
            });
            if let Some((a, c, l)) = out {
                crate::contour::edit(app, |e| {
                    e.accel = a;
                    e.color_accel = c;
                    e.link_accel = l;
                });
            }
        }
        "043b6202" => {
            let (cur, on) = (crate::contour::shown(app).last_fill, app.has_doc());
            if let Some(n) = fields::color_combo(ui, id, cur, 44.0, on, &tip(it)) {
                crate::contour::edit(app, |c| c.last_fill = n);
            }
        }
        // ---- presets
        "813ed9d7" | "5acbcefd" | "310bb1c2" | "35bd9145" | "dbddbac9" | "8516079c" => preset_list(app, ui, it, k),
        // ---- drop shadow
        "c12f9b1d" | "50c91730" | "a348d4ec" => {
            let s = first(app, |o| o.effects.drop_shadow.clone()).flatten();
            let persp = s.as_ref().is_some_and(|s| s.perspective);
            let (v, range, suffix) = match k {
                "c12f9b1d" => (s.as_ref().map(|s| s.angle), -360.0..=360.0, "°"),
                "50c91730" => (s.as_ref().map(|s| s.fade), 0.0..=100.0, ""),
                _ => (s.as_ref().map(|s| s.stretch), 0.0..=100.0, ""),
            };
            let on = s.is_some() && (persp || k == "50c91730");
            let n = if k == "c12f9b1d" { fields::spin(app, ui, id, lead(it), v, Fmt::Num(0, ""), 44.0, suffix, on, &tip(it)) } else { fields::slider(app, ui, id, lead(it), v, range.clone(), Fmt::Num(0, ""), 36.0, on, &tip(it)) };
            if let Some(n) = n {
                let n = n.clamp(*range.start(), *range.end());
                let k = k.to_string();
                edit_sel(app, "Drop Shadow", |o| {
                    if let Some(s) = &mut o.effects.drop_shadow {
                        match k.as_str() {
                            "c12f9b1d" => s.angle = n,
                            "50c91730" => s.fade = n,
                            _ => s.stretch = n,
                        }
                    }
                });
            }
        }
        "3be90ee0" => {
            let cur = first(app, |o| o.effects.drop_shadow.as_ref().map(|s| s.merge)).flatten();
            let mut pick = None;
            fields::combo(app, ui, Lead::None, cur.map(|m| m.name()).unwrap_or(MergeMode::Multiply.name()), (96.0, &MergeMode::ALL.map(|m| m.name())), cur.is_some(), &tip(it), |_, ui| {
                for m in MergeMode::ALL {
                    if ui.selectable_label(Some(m) == cur, m.name()).clicked() {
                        pick = Some(m);
                    }
                }
            });
            if let Some(m) = pick {
                edit_sel(app, "Drop Shadow", |o| {
                    if let Some(s) = &mut o.effects.drop_shadow {
                        s.merge = m;
                    }
                });
            }
        }
        // ---- envelope
        "dc2e1661" => {
            let names = ["Horizontal", "Original", "Putty", "Vertical"];
            let cur = first(app, |o| o.effects.envelope.as_ref().map(|e| e.mapping)).flatten().unwrap_or(to(app).env_mapping).min(3) as usize;
            let mut pick = None;
            fields::combo(app, ui, Lead::None, names[cur], (86.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i as u8);
                    }
                }
            });
            if let Some(m) = pick {
                app.settings.topts.env_mapping = m;
                edit_sel(app, "Envelope", |o| {
                    if let Some(e) = &mut o.effects.envelope {
                        e.mapping = m;
                    }
                });
            }
        }
        "45358c0d" | "702753dd" => {
            let names = ["Rectangular", "Freehand"];
            let mesh = k == "702753dd";
            let cur = if mesh { to(app).mesh_sel_mode } else { to(app).env_sel_mode }.min(1) as usize;
            let mut pick = None;
            fields::combo(app, ui, Lead::None, names[cur], (86.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i as u8);
                    }
                }
            });
            if let Some(m) = pick {
                if mesh {
                    app.settings.topts.mesh_sel_mode = m;
                } else {
                    app.settings.topts.env_sel_mode = m;
                }
            }
        }
        // ---- extrude
        "c4d81023" => {
            let cur = first(app, |o| o.effects.extrude.as_ref().map(|e| e.kind.min(5))).flatten();
            let mut pick = None;
            // the field shows the picture of the type, as the reference does; its name is in the
            // tooltip
            let tip = cur.map_or(tip(it), |k| format!("{}\n{}", tip(it), TYPES[k as usize]));
            let r = fields::combo(app, ui, Lead::None, "", 54.0, cur.is_some(), &tip, |_, ui| {
                for (i, n) in (0u8..).zip(TYPES) {
                    if ui.selectable_label(Some(i) == cur, (type_icon(i), n)).clicked() {
                        pick = Some(i);
                    }
                }
            });
            let ink = if cur.is_some() { crate::theme::TEXT() } else { crate::theme::DISABLED() };
            type_picture(ui.painter(), r.rect.with_max_x(r.rect.right() - 16.0), cur.unwrap_or(0), ink);
            if let Some(kd) = pick {
                edit_sel(app, "Extrude", |o| extrude::edit(o, |e, bb| e.set_kind(bb, kd)));
            }
        }
        "8258a95d" => {
            let vp = first(app, |o| Some(o.effects.extrude.as_ref()?.vanishing_point(extrude::base_box(o)?))).flatten();
            let zero = app.doc().map(|d| d.doc.settings.ruler_origin).unwrap_or_default();
            let f = len(app);
            let r = fields::stacked(app, ui, id, [Lead::Text("x:"), Lead::Text("y:")], [vp.map(|p| p.x - zero.x), vp.map(|p| p.y - zero.y)], f, 72.0, "", false, true, vp.is_some(), &tip(it));
            if r[0].is_some() || r[1].is_some() {
                edit_sel(app, "Extrude", |o| {
                    extrude::edit(o, |e, bb| {
                        let was = e.vanishing_point(bb);
                        e.set_vanishing_point(bb, Point::new(r[0].map_or(was.x, |x| x + zero.x), r[1].map_or(was.y, |y| y + zero.y)));
                    })
                });
            }
        }
        "4e85100f" => {
            let names = ["VP Locked to Object", "VP Locked to Page"];
            let cur = first(app, |o| o.effects.extrude.as_ref().map(|e| e.vp_page as usize)).flatten();
            let mut pick = None;
            fields::combo(app, ui, Lead::None, names[cur.unwrap_or(0)], (120.0, &names), cur.is_some(), &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(Some(i) == cur, *n).clicked() {
                        pick = Some(i == 1);
                    }
                }
            });
            if let Some(p) = pick {
                edit_sel(app, "Extrude", |o| {
                    if let Some(e) = &mut o.effects.extrude {
                        e.vp_page = p;
                    }
                });
            }
        }
        "ec74696e" => extrude_rotation(app, ui, it),
        "ae7d2ef8" => extrude_color(app, ui, it),
        "1141b984" => extrude_bevel(app, ui, it),
        "18b8f2fe" => extrude_lights(app, ui, it),
        // ---- mesh
        "4e3bf79e" => {
            let m = mesh_now(app);
            let c = m.as_ref().and_then(|m| mesh_nodes(app, m).first().and_then(|i| m.colors.get(*i)).copied());
            if let Some(Some(n)) = fields::color_combo(ui, id, c, 44.0, m.is_some(), &tip(it)) {
                edit_mesh(app, "Mesh Fill Color", |m, nodes| {
                    for i in nodes {
                        if let Some(c) = m.colors.get_mut(*i) {
                            *c = n;
                        }
                    }
                });
            }
        }
        "87ee070f" => {
            let m = mesh_now(app);
            let a = m.as_ref().map(|m| mesh_nodes(app, m).first().and_then(|i| m.alpha.get(*i)).copied().unwrap_or(0.0));
            if let Some(v) = fields::slider(app, ui, id, lead(it), a, 0.0..=100.0, Fmt::Num(0, ""), 36.0, m.is_some(), &tip(it)) {
                let v = v.clamp(0.0, 100.0);
                edit_mesh(app, "Mesh Transparency", |m, nodes| {
                    if m.alpha.len() != m.colors.len() {
                        m.alpha = vec![0.0; m.colors.len()];
                    }
                    for i in nodes {
                        m.alpha[*i] = v;
                    }
                });
            }
        }
        // ---- knife
        "54551d79" => {
            let names = ["None", "Create Gap", "Overlap"];
            let cur = to(app).knife_span.min(2) as usize;
            let mut pick = None;
            fields::combo(app, ui, lead(it), names[cur], (90.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i as u8);
                    }
                }
            });
            if let Some(i) = pick {
                app.settings.topts.knife_span = i;
            }
        }
        "025cbe54" => {
            let f = len(app);
            let on = doc && to(app).knife_span != 0;
            if let Some(v) = fields::spin(app, ui, id, lead(it), Some(to(app).knife_width), f, 64.0, "", on, &tip(it)) {
                app.settings.topts.knife_width = v.max(0.0);
            }
        }
        "ca36a3fe" => {
            let names = ["Automatic", "Convert Outlines to Objects", "Keep Outlines"];
            let cur = to(app).knife_outline.min(2) as usize;
            let mut pick = None;
            fields::combo(app, ui, lead(it), names[cur], (90.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i as u8);
                    }
                }
            });
            if let Some(i) = pick {
                app.settings.topts.knife_outline = i;
            }
        }
        // ---- LiveSketch
        "e1bacb9a" => {
            if let Some(v) = fields::slider(app, ui, id, lead(it), Some(to(app).ls_timer * 1000.0), 0.0..=5000.0, Fmt::Num(0, " ms"), 52.0, doc, &tip(it)) {
                app.settings.topts.ls_timer = v.clamp(0.0, 5000.0) / 1000.0;
            }
        }
        "434e1ea6" => {
            let f = len(app);
            let on = doc && to(app).ls_include;
            if let Some(v) = fields::spin(app, ui, id, lead(it), Some(to(app).ls_distance), f, 64.0, "", on, &tip(it)) {
                app.settings.topts.ls_distance = v.max(0.0);
            }
        }
        "69a9369a" => {
            if let Some(v) = fields::slider(app, ui, id, lead(it), Some(to(app).ls_smoothing), 0.0..=100.0, Fmt::Num(0, ""), 36.0, doc, &tip(it)) {
                app.settings.topts.ls_smoothing = v.clamp(0.0, 100.0);
            }
        }
        // ---- No Selection: autofit page
        "8c346693" => {
            let mut fit = false;
            let mut margin = app.settings.topts.autofit_margin;
            fields::panel(app, ui, lead(it), "Autofit page", (96.0, &["Autofit page"]), doc, &tip(it), |_, ui| {
                ui.horizontal(|ui| {
                    ui.label("Margins:");
                    ui.add(egui::DragValue::new(&mut margin).range(0.0..=720.0).suffix(" pt"));
                });
                if ui.button("Autofit page").clicked() {
                    fit = true;
                    ui.close();
                }
            });
            app.settings.topts.autofit_margin = margin;
            if fit {
                autofit_page(app, margin);
            }
        }
        // ---- roughen and smudge
        "3f3e838d" | "58166437" | "b7390bcf" => {
            let t = to(app);
            let (v, range) = match k {
                "3f3e838d" => (t.rough_freq, 1.0..=10.0),
                "58166437" => (t.rough_dryout, -10.0..=10.0),
                _ => (t.smudge_dryout, -10.0..=10.0),
            };
            if let Some(n) = fields::spin(app, ui, id, lead(it), Some(v), Fmt::Num(0, ""), 40.0, "", doc, &tip(it)) {
                let n = n.clamp(*range.start(), *range.end());
                let t = &mut app.settings.topts;
                match k {
                    "3f3e838d" => t.rough_freq = n,
                    "58166437" => t.rough_dryout = n,
                    _ => t.smudge_dryout = n,
                }
            }
        }
        "f7896706" | "80f39bb5" | "e72bd653" | "d3767023" => {
            let t = to(app);
            let (v, on) = match k {
                "f7896706" => (t.rough_tilt, t.rough_use_tilt),
                "80f39bb5" => (t.smudge_tilt, t.smudge_use_tilt),
                "e72bd653" => (t.rough_bearing, t.rough_fixed),
                _ => (t.smudge_bearing, t.smudge_use_bearing),
            };
            if let Some(n) = fields::spin(app, ui, id, lead(it), Some(v), Fmt::Num(0, ""), 44.0, "°", doc && on, &tip(it)) {
                let t = &mut app.settings.topts;
                match k {
                    "f7896706" => t.rough_tilt = n.clamp(15.0, 90.0),
                    "80f39bb5" => t.smudge_tilt = n.clamp(15.0, 90.0),
                    "e72bd653" => t.rough_bearing = n.rem_euclid(360.0),
                    _ => t.smudge_bearing = n.rem_euclid(360.0),
                }
            }
        }
        "9152289a" => {
            let names = ["Auto", "Fixed Direction"];
            let cur = to(app).rough_fixed as usize;
            let mut pick = None;
            fields::combo(app, ui, lead(it), names[cur], (76.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i == 1);
                    }
                }
            });
            if let Some(f) = pick {
                app.settings.topts.rough_fixed = f;
            }
        }
        // ---- Smart Fill
        "ff16ea05" | "776d4991" => {
            let names = ["Use Default", "Specify", "No Fill"];
            let names = if k == "776d4991" { ["Use Default", "Specify", "No Outline"] } else { names };
            let fill = k == "ff16ea05";
            let cur = if fill { to(app).sf_fill_src } else { to(app).sf_outline_src }.min(2) as usize;
            let mut pick = None;
            fields::combo(app, ui, lead(it), names[cur], (90.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i as u8);
                    }
                }
            });
            if let Some(i) = pick {
                if fill {
                    app.settings.topts.sf_fill_src = i;
                } else {
                    app.settings.topts.sf_outline_src = i;
                }
            }
        }
        "da03d9b2" | "777158e5" => {
            let fill = k == "da03d9b2";
            let t = to(app);
            let (c, on) = if fill { (t.sf_fill, t.sf_fill_src == 1) } else { (t.sf_outline, t.sf_outline_src == 1) };
            if let Some(Some(n)) = fields::color_combo(ui, id, Some(c), 44.0, doc && on, &tip(it)) {
                if fill {
                    app.settings.topts.sf_fill = n;
                } else {
                    app.settings.topts.sf_outline = n;
                }
            }
        }
        "40914202" => {
            let f = len(app);
            let on = doc && to(app).sf_outline_src == 1;
            if let Some(v) = fields::spin(app, ui, id, lead(it), Some(to(app).sf_outline_w), f, 64.0, "", on, &tip(it)) {
                app.settings.topts.sf_outline_w = v.max(0.0);
            }
        }
        // ---- text: variable fonts
        "f9fa8b73" => super::text::variable_axes(app, ui, it),
        // ---- Variable Outline
        "82c3fe82" => vo_sides(app, ui, it),
        "5366316d" => {
            let v = vo_now(app);
            let node = v.as_ref().and_then(|(n, _)| app.ts.vo_node.and_then(|i| n.get(i)).copied());
            let total = v.as_ref().map(|(n, _)| node.map(|w| w.side1 + w.side2).unwrap_or_else(|| n.iter().map(|w| w.side1 + w.side2).fold(0.0, f64::max)));
            let f = len(app);
            if let Some(nv) = fields::spin(app, ui, id, lead(it), Some(total.unwrap_or(0.0)), f, 64.0, "", app.has_selection(), &tip(it)) {
                let nv = nv.max(0.0);
                let sel = app.ts.vo_node;
                edit_vo(app, "Variable Outline", |nodes, _| {
                    for (i, w) in nodes.iter_mut().enumerate() {
                        if sel.is_some_and(|s| s != i) {
                            continue;
                        }
                        let tot = w.side1 + w.side2;
                        let (a, b) = if tot > 1e-9 { (w.side1 / tot, w.side2 / tot) } else { (0.5, 0.5) };
                        w.side1 = nv * a;
                        w.side2 = nv * b;
                    }
                });
            }
        }
        // ---- Impact
        "35685e5e" => {
            let names = ["Radial", "Parallel"];
            let cur = to(app).impact_parallel as usize;
            let mut pick = None;
            fields::combo(app, ui, Lead::None, names[cur], (110.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i == 1);
                    }
                }
            });
            if let Some(p) = pick {
                app.settings.topts.impact_parallel = p;
            }
        }
        "8a900699" => {
            if let Some(v) = fields::spin(app, ui, id, lead(it), Some(to(app).impact_angle), Fmt::Num(3, ""), 72.0, "°", doc, &tip(it)) {
                app.settings.topts.impact_angle = v.rem_euclid(360.0);
            }
        }
        "e47e1286" => {
            let names = ["Aligned Start and End", "Random Start", "Random End", "Random Start and End"];
            let cur = to(app).impact_ends.min(3) as usize;
            let mut pick = None;
            fields::combo(app, ui, lead(it), "", 16.0, doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i as u8);
                    }
                }
            });
            if let Some(i) = pick {
                app.settings.topts.impact_ends = i;
            }
        }
        "ad96f380" | "365e0804" => {
            let width = k == "ad96f380";
            let v = if width { to(app).impact_width } else { to(app).impact_spacing };
            let f = len(app);
            let r = fields::stacked(app, ui, id, [Lead::Text("Min:"), Lead::Text("Max:")], [Some(v[0]), Some(v[1])], f, 76.0, "", true, true, doc, &tip(it));
            let t = &mut app.settings.topts;
            let target = if width { &mut t.impact_width } else { &mut t.impact_spacing };
            if let Some(a) = r[0] {
                target[0] = a.max(0.01);
                target[1] = target[1].max(target[0]);
            }
            if let Some(b) = r[1] {
                target[1] = b.max(0.01);
                target[0] = target[0].min(target[1]);
            }
        }
        "540626c7" | "7d6faf67" => {
            let width = k == "540626c7";
            let v = if width { to(app).impact_width_steps } else { to(app).impact_spacing_steps };
            if let Some(n) = fields::spin(app, ui, id, lead(it), Some(v as f64), Fmt::Num(0, ""), 56.0, "", doc, &tip(it)) {
                let n = n.clamp(0.0, 100.0) as u32;
                if width {
                    app.settings.topts.impact_width_steps = n;
                } else {
                    app.settings.topts.impact_spacing_steps = n;
                }
            }
        }
        "cdde1036" => {
            let names = ["Wedge", "Tapered Both Ends", "Tapered Start", "Straight"];
            let cur = to(app).impact_style.min(3) as usize;
            let mut pick = None;
            fields::combo(app, ui, Lead::None, names[cur], (110.0, &names), doc, &tip(it), |_, ui| {
                for (i, n) in names.iter().enumerate() {
                    if ui.selectable_label(i == cur, *n).clicked() {
                        pick = Some(i as u8);
                    }
                }
            });
            if let Some(i) = pick {
                app.settings.topts.impact_style = i;
            }
        }
        "2a3b278d" => {
            if let Some(v) = fields::slider(app, ui, id, lead(it), Some(to(app).impact_widest), 0.0..=100.0, Fmt::Num(0, " %"), 44.0, doc, &tip(it)) {
                app.settings.topts.impact_widest = v.clamp(0.0, 100.0);
            }
        }
        _ => return false,
    }
    true
}

// ----------------------------------------------------------------------------- field bodies

fn table_now(app: &AnyVectorApp) -> Option<vector_core::object::TableObj> {
    selected_kind(app, |k| if let ObjKind::Table(t) = k { Some(t.clone()) } else { None })
}

fn edit_table(app: &mut AnyVectorApp, label: &str, f: impl Fn(&mut vector_core::object::TableObj, Option<vector_core::object::CellRange>)) {
    let range = table_now(app).and_then(|t| app.ts.table_range(&t));
    edit_sel(app, label, |o| {
        if let ObjKind::Table(t) = &mut o.kind {
            f(t, range);
        }
    });
}

fn table_color(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item, k: &str) {
    let t = table_now(app);
    let fill = k == "b7c1aca1";
    let range = t.as_ref().and_then(|t| app.ts.table_range(t));
    let cur = t.as_ref().map(|t| match (fill, range) {
        (true, Some(r)) => t.cell(r[0], r[1]).fill,
        (true, None) => first(app, |o| o.style.fill.main_color()).flatten(),
        (false, _) => Some(t.border),
    });
    if let Some(n) = fields::color_combo(ui, pid(ui, k), cur.flatten(), 44.0, t.is_some(), &tip(it)) {
        if fill && range.is_none() {
            edit_sel(app, "Table Fill", |o| o.style.fill = n.map(Fill::Solid).unwrap_or(Fill::None));
            return;
        }
        edit_table(app, if fill { "Cell Fill" } else { "Table Border" }, |t, r| {
            if fill {
                if let Some(r) = r {
                    for row in r[0]..=r[2] {
                        for col in r[1]..=r[3] {
                            t.cell_mut(row, col).fill = n;
                        }
                    }
                }
            } else if let Some(c) = n {
                t.border = c;
            }
        });
    }
}

fn table_options(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let t = table_now(app);
    let on = t.is_some();
    let mut out = None;
    fields::panel(app, ui, Lead::None, "Options", (70.0, &["Options"]), on, &tip(it), |_, ui| {
        let Some(t) = &t else { return };
        let mut auto = t.auto_resize;
        let mut sep = t.spacing.is_some();
        let (mut h, mut v) = t.spacing.unwrap_or((2.0, 2.0));
        let mut ch = ui.checkbox(&mut auto, "Automatically resize cells while typing").changed();
        ch |= ui.checkbox(&mut sep, "Separated cell borders").changed();
        ui.add_enabled_ui(sep, |ui| {
            ui.horizontal(|ui| {
                ui.label("Horizontal cell spacing:");
                ch |= ui.add(egui::DragValue::new(&mut h).range(0.0..=72.0).suffix(" pt")).changed();
            });
            ui.horizontal(|ui| {
                ui.label("Vertical cell spacing:");
                ch |= ui.add(egui::DragValue::new(&mut v).range(0.0..=72.0).suffix(" pt")).changed();
            });
        });
        if ch {
            out = Some((auto, sep.then_some((h, v))));
        }
    });
    if let Some((auto, sp)) = out {
        edit_table(app, "Table Options", |t, _| {
            t.auto_resize = auto;
            t.spacing = sp;
            if auto {
                t.fit_rows();
            }
        });
    }
}

fn table_margins(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let t = table_now(app);
    let m = t.as_ref().map(|t| t.margins);
    let (u, dpi) = crate::lengths::world(app);
    let text = m.map(|m| u.format(m[0], dpi)).unwrap_or_default();
    let mut out = None;
    fields::panel(app, ui, Lead::Text("Margins"), &text, 70.0, t.is_some(), &tip(it), |_, ui| {
        let Some(mut m) = m else { return };
        let mut lock = m.iter().all(|x| (x - m[0]).abs() < 1e-9);
        let mut ch = false;
        for (i, n) in ["Top:", "Bottom:", "Left:", "Right:"].iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(*n);
                if ui.add(egui::DragValue::new(&mut m[i]).range(0.0..=144.0).suffix(" pt")).changed() {
                    ch = true;
                    if lock {
                        let v = m[i];
                        m = [v; 4];
                    }
                }
            });
        }
        ch |= ui.checkbox(&mut lock, "Lock margins").changed();
        if ch {
            out = Some(m);
        }
    });
    if let Some(m) = out {
        edit_table(app, "Cell Margins", |t, _| {
            t.margins = m;
            if t.auto_resize {
                t.fit_rows();
            }
        });
    }
}

fn table_cell_size(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let t = table_now(app);
    let range = t.as_ref().and_then(|t| app.ts.table_range(t));
    let size = t.as_ref().zip(range).map(|(t, r)| (t.col_widths[r[1]], t.row_heights[r[0]]));
    let f = len(app);
    let r = fields::stacked(app, ui, pid(ui, "6d3cf7ea"), [Lead::Icon("size_w"), Lead::Icon("size_h")], [size.map(|s| s.0), size.map(|s| s.1)], f, 76.0, "", true, true, size.is_some(), &tip(it));
    if size.is_some() && (r[0].is_some() || r[1].is_some()) {
        edit_table(app, "Cell Size", |t, rg| {
            let Some(rg) = rg else { return };
            if let Some(w) = r[0] {
                for c in rg[1]..=rg[3] {
                    t.col_widths[c] = w.max(1.0);
                }
            }
            if let Some(h) = r[1] {
                for rr in rg[0]..=rg[2] {
                    t.row_heights[rr] = h.max(1.0);
                }
            }
        });
    }
}

fn wrap_text(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let on = app.has_selection();
    // text wraps around the whole PowerClip, so the setting is the PowerClip's own
    let cur = app.doc().and_then(|d| d.doc.find(*d.selection.first()?)?.effects.wrap);
    let mut out: Option<Option<TextWrap>> = None;
    fields::panel(app, ui, Lead::Icon(if it.icon.is_empty() { "wrap_text" } else { it.icon }), "", 16.0, on, &tip(it), |_, ui| {
        if ui.selectable_label(cur.is_none(), "None").clicked() {
            out = Some(None);
        }
        let mut group = "";
        for (i, (g, n)) in WRAP_STYLES.iter().enumerate() {
            if *g != group {
                ui.separator();
                ui.label(egui::RichText::new(*g).color(crate::theme::TEXT_DIM()));
                group = g;
            }
            if ui.selectable_label(cur.is_some_and(|w| w.style == i as u8), *n).clicked() {
                out = Some(Some(TextWrap { style: i as u8, offset: cur.map(|w| w.offset).unwrap_or(8.0) }));
            }
        }
        ui.separator();
        ui.add_enabled_ui(cur.is_some(), |ui| {
            ui.horizontal(|ui| {
                ui.label("Text wrap offset:");
                let mut off = cur.map(|w| w.offset).unwrap_or(8.0);
                if ui.add(egui::DragValue::new(&mut off).range(0.0..=720.0).suffix(" pt")).changed() {
                    if let Some(w) = cur {
                        out = Some(Some(TextWrap { offset: off, ..w }));
                    }
                }
            });
        });
    });
    if let Some(w) = out {
        edit_whole(app, "Wrap Paragraph Text", |o| o.effects.wrap = w);
        if let Some(d) = app.doc_mut() {
            d.doc.update_text_flow();
        }
    }
}

fn dim_arrow(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let cur = dimension_now(app).map(|d| d.arrow).unwrap_or(to(app).dim_arrow);
    let choices = crate::dialogs::object::arrow_choices(app);
    let mut pick: Option<Option<ArrowHead>> = None;
    let r = fields::combo(app, ui, Lead::None, "", 48.0, app.has_doc(), &super::arrow_tip(app, it, cur), |_, ui| {
        if ui.selectable_label(cur.is_none(), "None").clicked() {
            pick = Some(None);
        }
        for (a, name) in &choices {
            if ui.selectable_label(cur == Some(*a), name).clicked() {
                pick = Some(Some(*a));
            }
        }
    });
    super::show_arrow(app, ui, r.rect, cur, false, app.has_doc());
    if let Some(a) = pick {
        crate::dialogs::object::ensure_arrow(app, a);
        set_dim(app, |d| d.arrow = a, |t| t.dim_arrow = a);
    }
}

fn dim_ext(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let d = dimension_now(app);
    let (gap, ext) = d.as_ref().map(|d| (d.ext_gap, d.ext_len)).unwrap_or((to(app).dim_ext_gap, to(app).dim_ext_len));
    let mut out = None;
    fields::panel(app, ui, lead(it), "", 16.0, app.has_doc(), &tip(it), |_, ui| {
        let mut use_gap = gap > 0.0;
        let mut g = if gap > 0.0 { gap } else { 2.0 };
        let mut use_ext = ext.is_some();
        let mut e = ext.unwrap_or(2.0);
        let mut ch = false;
        ui.horizontal(|ui| {
            ch |= ui.checkbox(&mut use_gap, "Gap to object:").changed();
            ch |= ui.add_enabled(use_gap, egui::DragValue::new(&mut g).range(0.0..=144.0).suffix(" pt")).changed();
        });
        ui.horizontal(|ui| {
            ch |= ui.checkbox(&mut use_ext, "Extend beyond dimension line:").changed();
            ch |= ui.add_enabled(use_ext, egui::DragValue::new(&mut e).range(0.0..=144.0).suffix(" pt")).changed();
        });
        if ch {
            out = Some((if use_gap { g } else { 0.0 }, use_ext.then_some(e)));
        }
    });
    if let Some((g, e)) = out {
        set_dim(
            app,
            |d| {
                d.ext_gap = g;
                d.ext_len = e;
            },
            |t| {
                t.dim_ext_gap = g;
                t.dim_ext_len = e;
            },
        );
    }
}

fn brush_picker(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let cur = to(app).paint_brush.min(BRUSHES.len() - 1);
    let favs = to(app).paint_favorites.clone();
    let mut pick = None;
    let mut fav = None;
    fields::panel(app, ui, Lead::None, BRUSHES[cur].0, (120.0, &BRUSHES.iter().map(|b| b.0).collect::<Vec<_>>()[..]), app.has_doc(), &tip(it), |_, ui| {
        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
            if !favs.is_empty() {
                ui.label(egui::RichText::new("Favorites").color(crate::theme::TEXT_DIM()));
                for &b in &favs {
                    if let Some(br) = BRUSHES.get(b) {
                        if ui.selectable_label(b == cur, br.0).clicked() {
                            pick = Some(b);
                        }
                    }
                }
                ui.separator();
            }
            for (i, b) in BRUSHES.iter().enumerate() {
                ui.horizontal(|ui| {
                    let star = if favs.contains(&i) { "★" } else { "☆" };
                    if ui.small_button(star).on_hover_text(if favs.contains(&i) { "Remove from Favorites" } else { "Add to Favorites" }).clicked() {
                        fav = Some(i);
                    }
                    if ui.selectable_label(i == cur, b.0).clicked() {
                        pick = Some(i);
                    }
                });
            }
        });
    });
    if let Some(i) = fav {
        let f = &mut app.settings.topts.paint_favorites;
        if let Some(p) = f.iter().position(|x| *x == i) {
            f.remove(p);
        } else {
            f.push(i);
        }
    }
    if let Some(b) = pick {
        choose_brush(app, b);
    }
}

fn eye_lists(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item, k: &str) {
    let (title, names): (&str, &[&str]) = match k {
        "838eac73" => ("Properties", &["Outline", "Fill", "Text"]),
        "90637942" => ("Transformations", &["Size", "Rotation", "Position"]),
        _ => ("Effects", &["Perspective", "Envelope", "Blend", "Extrude", "Contour", "Lens", "PowerClip", "Drop Shadow", "Distortion"]),
    };
    let mut vals: Vec<bool> = match k {
        "838eac73" => to(app).eye_props.to_vec(),
        "90637942" => to(app).eye_xforms.to_vec(),
        _ => to(app).eye_effects.to_vec(),
    };
    let mut changed = false;
    fields::panel(app, ui, Lead::None, title, (96.0, &[title]), app.has_doc(), &tip(it), |_, ui| {
        changed = checks(ui, names, &mut vals);
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Select All").clicked() {
                vals.iter_mut().for_each(|v| *v = true);
                changed = true;
            }
            if ui.button("Clear All").clicked() {
                vals.iter_mut().for_each(|v| *v = false);
                changed = true;
            }
        });
    });
    if changed {
        let t = &mut app.settings.topts;
        match k {
            "838eac73" => t.eye_props.copy_from_slice(&vals),
            "90637942" => t.eye_xforms.copy_from_slice(&vals),
            _ => t.eye_effects.copy_from_slice(&vals),
        }
    }
}

fn preset_list(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item, k: &str) {
    let Some(&(_, _, _, effect)) = PRESET_LISTS.iter().find(|p| p.0 == k) else { return };
    let names = preset_names(app, effect);
    let cur = to(app).preset_sel.get(effect).filter(|n| names.contains(n)).cloned();
    let saved = |app: &AnyVectorApp, n: &String| to(app).presets.get(effect).and_then(|l| l.iter().find(|p| p.0 == *n)).map(|p| p.1.clone());
    let mut pick = None;
    fields::combo(app, ui, Lead::None, cur.as_deref().unwrap_or("Presets..."), (110.0, &["Presets..."]), app.has_doc(), &tip(it), |app, ui| {
        if names.is_empty() {
            ui.label(egui::RichText::new("No presets saved").color(crate::theme::TEXT_DIM()));
        }
        for n in &names {
            let on = cur.as_ref() == Some(n);
            // an extrusion has a picture of its type (#184)
            let kind = saved(app, n).filter(|_| effect == "Extrude").and_then(|j| serde_json::from_str::<ExtrudeEffect>(&j).ok()).map(|e| e.kind);
            let row = match kind {
                Some(k) => ui.selectable_label(on, (type_icon(k), n)),
                None => ui.selectable_label(on, n),
            };
            if row.clicked() {
                pick = Some(n.clone());
            }
        }
    });
    if let Some(n) = pick {
        let json = saved(app, &n);
        app.settings.topts.preset_sel.insert(effect.to_string(), n);
        if let Some(j) = json {
            apply_preset(app, effect, &j);
        }
    }
}

/// The Extrude tool's drop-down panels: the pages of the Extrude docker.
fn extrude_panel(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item, label: &str, page: impl Fn(&mut AnyVectorApp, &mut Ui, &mut vector_core::object::ExtrudeEffect) -> bool) {
    let e = first(app, |o| o.effects.extrude.clone()).flatten();
    let mut out = None;
    fields::panel(app, ui, lead(it), "", 16.0, e.is_some(), &tip(it), |app, ui| {
        let Some(mut e) = e.clone() else { return };
        ui.set_width(220.0);
        if page(app, ui, &mut e) {
            out = Some((e, live_key(ui)));
        }
    });
    if let Some((e, live)) = out {
        // (a drag is one undo step)
        app.ts.live_slider = live;
        edit_sel(app, label, |o| {
            if o.effects.extrude.is_some() {
                extrude::put(o, &e);
            }
        });
    }
}

fn extrude_rotation(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    extrude_panel(app, ui, it, "Extrude Rotation", |app, ui, e| crate::dockers::extrude_pages::rotation_ui(&mut app.icons, ui, e, true));
}

fn extrude_color(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    extrude_panel(app, ui, it, "Extrude Color", |_, ui, e| crate::dockers::extrude_pages::color_ui(ui, e, true));
}

fn extrude_bevel(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    extrude_panel(app, ui, it, "Extrude Bevel", |app, ui, e| {
        let (un, dpi) = crate::lengths::world(app);
        crate::dockers::extrude_pages::bevel_ui(&mut app.icons, ui, e, true, un, dpi)
    });
}

fn extrude_lights(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    extrude_panel(app, ui, it, "Extrude Lighting", |app, ui, e| {
        let mut sel = app.dockers.ui.ex_light;
        let c = crate::dockers::extrude_pages::lighting_ui(ui, e, true, &mut sel);
        app.dockers.ui.ex_light = sel;
        c
    });
}

fn vo_sides(app: &mut AnyVectorApp, ui: &mut Ui, it: &Item) {
    let v = vo_now(app);
    let node = v.as_ref().and_then(|(n, _)| app.ts.vo_node.and_then(|i| n.get(i)).copied());
    let shown = node.map(|w| (w.side1, w.side2)).or_else(|| v.as_ref().and_then(|(n, _)| n.first().map(|w| (w.side1, w.side2))));
    let f = len(app);
    let r = fields::stacked(app, ui, pid(ui, "82c3fe82"), [Lead::Text("Side 1:"), Lead::Text("Side 2:")], [Some(shown.map(|s| s.0).unwrap_or(0.0)), Some(shown.map(|s| s.1).unwrap_or(0.0))], f, 60.0, "", false, true, app.has_selection(), &tip(it));
    if r[0].is_none() && r[1].is_none() {
        return;
    }
    let lock = to(app).vo_lock;
    let sel = app.ts.vo_node;
    edit_vo(app, "Variable Outline", |nodes, _| {
        for (i, w) in nodes.iter_mut().enumerate() {
            if sel.is_some_and(|s| s != i) {
                continue;
            }
            let ratio = if w.side1 > 1e-9 { w.side2 / w.side1 } else { 1.0 };
            if let Some(a) = r[0] {
                w.side1 = a.max(0.0);
                if lock {
                    w.side2 = w.side1 * ratio;
                }
            }
            if let Some(b) = r[1] {
                let inv = if w.side2 > 1e-9 { w.side1 / w.side2 } else { 1.0 };
                w.side2 = b.max(0.0);
                if lock {
                    w.side1 = w.side2 * inv;
                }
            }
        }
    });
}

/// Curve Smoothness of the Shape tool: fewer nodes on the selected curves.
fn smooth_nodes(app: &mut AnyVectorApp, v: f64) {
    if v <= 0.0 {
        return;
    }
    let Some(d) = app.doc_mut() else { return };
    let ids: Vec<_> = d.node_sel.iter().map(|n| n.0).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    d.modify("Curve Smoothness", |doc, _| {
        for id in &ids {
            let Some(o) = doc.find_mut(*id) else { continue };
            let ObjKind::Path(np) = &o.kind else { continue };
            let bez = np.to_bez();
            use kurbo::Shape;
            let diag = bez.bounding_box().size().to_vec2().hypot().max(1.0);
            let simple = vector_core::geom::simplify_path(&bez, diag * 0.002 * v);
            o.kind = ObjKind::Path(vector_core::path::NodePath::from_bez(&simple));
        }
    });
    if let Some(d) = app.doc_mut() {
        d.node_sel.clear();
    }
}

/// Autofit page: the page takes the size of the objects on it, plus the margins.
fn autofit_page(app: &mut AnyVectorApp, margin: f64) {
    let Some(d) = app.doc_mut() else { return };
    let page = d.page;
    let bb = vector_core::object::union_bounds(d.doc.pages[page].all_objects().map(|o| d.doc.bounds_of(o)));
    if bb.width() <= 0.0 && bb.height() <= 0.0 {
        return;
    }
    let r = bb.inflate(margin, margin);
    d.modify("Autofit Page", |doc, _| {
        let shift = Vec2::new(-r.x0, -r.y0);
        let ids: Vec<_> = doc.pages[page].layers.iter().flat_map(|l| l.objects.iter().map(|o| o.id)).collect();
        doc.transform_objects(&ids, Affine::translate(shift));
        let pg = &mut doc.pages[page];
        pg.width = r.width();
        pg.height = r.height();
        for g in pg.guides.iter_mut() {
            g.pos += shift;
        }
    });
    if let Some(d) = app.doc_mut() {
        d.zoom_page();
    }
}

// ----------------------------------------------------------------------------- dialogs

/// Shape tool ▸ Align: line up the selected nodes horizontally, vertically or both.
pub fn node_align_dialog(app: &mut AnyVectorApp, ctx: &egui::Context) {
    let Some(mut v) = app.dialogs.node_align else { return };
    let (mut ok, mut cancel) = (false, false);
    let ((), dismissed) = crate::dialogs::window(ctx, "node_align", "Node Align", egui::vec2(260.0, 170.0), |ui| {
        ui.add_space(10.0);
        ui.checkbox(&mut v[0], "Align horizontal");
        ui.checkbox(&mut v[1], "Align vertical");
        ui.add_enabled(v[0] && v[1], egui::Checkbox::new(&mut v[2], "Align control points"));
        let (o, c) = crate::dialogs::ok_cancel_plain(ui, v[0] || v[1]);
        ok = o;
        cancel = c;
    });
    if cancel || dismissed {
        app.dialogs.node_align = None;
        return;
    }
    if !ok {
        app.dialogs.node_align = Some(v);
        return;
    }
    app.dialogs.node_align = None;
    let Some(d) = app.doc_mut() else { return };
    let nodes = d.node_sel.clone();
    if nodes.len() < 2 {
        return;
    }
    // the nodes line up on the last selected one (as in the original); with both directions,
    // they all meet at its position
    let Some(&(lid, ls, ln)) = nodes.last() else { return };
    let anchor = d.doc.find(lid).and_then(|o| if let ObjKind::Path(np) = &o.kind { np.subpaths.get(ls).and_then(|s| s.nodes.get(ln)).map(|n| o.transform * n.p) } else { None });
    let Some(target) = anchor else { return };
    d.modify("Align Nodes", |doc, _| {
        for (id, si, ni) in &nodes {
            let Some(o) = doc.find_mut(*id) else { continue };
            let tr = o.transform;
            let inv = tr.inverse();
            let ObjKind::Path(np) = &mut o.kind else { continue };
            let Some(n) = np.subpaths.get_mut(*si).and_then(|s| s.nodes.get_mut(*ni)) else { continue };
            let wp = tr * n.p;
            // horizontal alignment puts the nodes on one horizontal line (same y)
            let q = Point::new(if v[1] { target.x } else { wp.x }, if v[0] { target.y } else { wp.y });
            let dv = inv * q - n.p;
            n.p += dv;
            if v[2] {
                n.c_in = n.p;
                n.c_out = n.p;
            } else {
                n.c_in += dv;
                n.c_out += dv;
            }
        }
    });
}

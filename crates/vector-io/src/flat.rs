//! Flattening of the document model into simple drawing primitives shared by the SVG and PDF
//! exporters. Anything that has no faithful vector equivalent is rasterized with the renderer.

use kurbo::{Affine, BezPath, ParamCurveArclen as _, Rect, Shape};
use vector_core::color::Color;
use vector_core::document::Document;
use vector_core::extrude;
use vector_core::geom;
use vector_core::object::*;
use vector_core::offset::{Corner, Silhouette};
use vector_core::style::*;
use vector_core::text;

#[derive(Clone, Debug)]
pub enum Paint {
    Solid(Color),
    /// Gradient with `space` mapping the unit square (gradient coordinates) to document space.
    Gradient(Gradient, Affine),
}

#[derive(Clone, Debug)]
pub struct StrokeStyle {
    pub width: f64,
    pub join: LineJoin,
    pub cap: LineCap,
    pub dash: Vec<f64>,
    pub miter: f64,
    /// Calligraphy: how wide the nib is across (percent of the width) and its angle (degrees).
    pub nib: Option<(f64, f64)>,
    /// The dashes are stretched so that a whole one ends the path.
    pub aligned: bool,
}

impl StrokeStyle {
    fn plain(width: f64, join: LineJoin, cap: LineCap, miter: f64) -> StrokeStyle {
        StrokeStyle { width, join, cap, dash: vec![], miter, nib: None, aligned: false }
    }

    /// The outline of an object along `path`, in page points.
    fn of(ol: &Outline, path: &BezPath) -> StrokeStyle {
        let nib = (ol.stretch > 0.0 && (ol.stretch - 100.0).abs() > 0.01).then_some((ol.stretch, ol.nib_angle));
        let mut s = StrokeStyle { nib, ..StrokeStyle::plain(ol.width, ol.join, ol.cap, ol.miter_limit) };
        s.dash = ol.dash_lengths();
        if ol.dash_mode == 1 && !s.dash.is_empty() {
            // aligned dashes: stretched so that a whole dash ends the path
            if s.dash.len() % 2 == 1 {
                s.dash.extend_from_within(..);
            }
            let len: f64 = (s.nib_space().inverse() * path.clone()).segments().map(|x| x.arclen(0.05)).sum();
            let (first, period) = (s.dash[0], s.dash.iter().sum::<f64>());
            if len > 0.0 && period > 0.0 {
                let k = len / (((len - first) / period).round().max(1.0) * period + first);
                s.dash.iter_mut().for_each(|d| *d *= k);
                s.aligned = true;
            }
        }
        s
    }

    /// The stretched space in which the nib is round.
    pub(crate) fn nib_space(&self) -> Affine {
        let (stretch, angle) = self.nib.unwrap_or((100.0, 0.0));
        Affine::rotate(-angle.to_radians()) * Affine::scale_non_uniform(1.0, stretch / 100.0)
    }

    /// The area a line of this style covers along `path` when it is `width` points wide.
    pub(crate) fn area(&self, path: &BezPath, width: f64) -> BezPath {
        let space = self.nib_space();
        let mut line = kurbo::Stroke::new(width.max(0.01)).with_join(to_join(self.join)).with_caps(to_cap(self.cap)).with_miter_limit(self.miter.max(1.0));
        if !self.dash.is_empty() {
            line = line.with_dashes(0.0, self.dash.iter().copied());
        }
        space * kurbo::stroke(space.inverse() * path.clone(), &line, &Default::default(), 0.05)
    }
}

#[derive(Clone, Debug)]
pub enum Prim {
    Fill { path: BezPath, paint: Paint, even_odd: bool },
    Stroke { path: BezPath, color: Color, style: StrokeStyle },
    /// Raster image: `xf` maps image pixel space to document space; `clip` is the visible region.
    Image { image: u64, xf: Affine, clip: BezPath },
    /// Pre-rendered pixels covering `rect` (document space), straight RGBA.
    Raster { rect: Rect, w: u32, h: u32, rgba: Vec<u8> },
    BeginGroup { opacity: f32, blend: MergeMode },
    EndGroup,
    BeginClip { path: BezPath },
    EndClip,
    /// Hyperlink area.
    Link { rect: Rect, url: String },
    /// Text kept as text (only with [`FlatOptions::text_as_text`]): `xf` maps the runs' local
    /// coordinates to document space.
    Text { xf: Affine, runs: Vec<TextRun>, stroke: Option<(Color, StrokeStyle)>, stroke_behind: bool },
}

/// Characters of one format on one line, each placed at its own x on a shared baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub text: String,
    /// The pen position of each character (one per `char` of `text`).
    pub x: Vec<f64>,
    pub y: f64,
    pub font: String,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub overline: bool,
    /// None: not filled.
    pub fill: Option<Color>,
}

#[derive(Clone, Debug)]
pub struct FlatOptions {
    /// Resolution for rasterized effects.
    pub raster_dpi: f64,
    /// Supported natively by the target (SVG yes, PDF no).
    pub conical_gradients: bool,
    pub repeat_gradients: bool,
    /// Every kind of fountain fill, stepped and rectangular ones included, is left to the target
    /// (CMX has them all).
    pub any_fountain: bool,
    /// Gradient stops with alpha supported natively.
    pub gradient_alpha: bool,
    pub printing: bool,
    /// Write text as text runs ([`Prim::Text`]) where the target can show it the same way
    /// (straight, unwarped text with a uniform or no fill); otherwise text becomes curves.
    pub text_as_text: bool,
}

pub struct Flattener<'a> {
    pub doc: &'a Document,
    pub opts: FlatOptions,
    pub out: Vec<Prim>,
    /// The page the objects are on: a lens then becomes a picture of what is under it there.
    pub(crate) lenses_on: Option<usize>,
    /// The symbols being taken apart, against one that has itself in it.
    symbols: Vec<u64>,
}

fn to_join(j: LineJoin) -> kurbo::Join {
    match j {
        LineJoin::Miter => kurbo::Join::Miter,
        LineJoin::Round => kurbo::Join::Round,
        LineJoin::Bevel => kurbo::Join::Bevel,
    }
}
fn to_cap(c: LineCap) -> kurbo::Cap {
    match c {
        LineCap::Butt => kurbo::Cap::Butt,
        LineCap::Round => kurbo::Cap::Round,
        LineCap::Square => kurbo::Cap::Square,
    }
}

impl<'a> Flattener<'a> {
    pub fn new(doc: &'a Document, opts: FlatOptions) -> Self {
        Flattener { doc, opts, out: vec![], lenses_on: None, symbols: vec![] }
    }

    pub fn page(&mut self, page: usize) {
        let Some(pg) = self.doc.pages.get(page) else { return };
        if let Some(bg) = pg.background {
            self.out.push(Prim::Fill { path: pg.rect().to_path(0.1), paint: Paint::Solid(bg), even_odd: false });
        }
        let doc = self.doc;
        for (_, _, l) in doc.layers_on_page(page) {
            if !l.visible || (self.opts.printing && !l.printable) {
                continue;
            }
            for o in &l.objects {
                let o = doc.object_on_page(o, page);
                self.object(&o);
            }
        }
    }

    pub(crate) fn needs_raster(&self, o: &Object) -> bool {
        let e = &o.effects;
        if o.cast_shadow().is_some()
            || e.inner_shadow.is_some()
            || e.lens.is_some()
            || !e.bitmap.is_empty()
            || e.bevel.is_some()
            || matches!(o.style.transparency, Transparency::Gradient(_) | Transparency::Pattern { .. })
        {
            return true;
        }
        if matches!(o.kind, ObjKind::Group(_) | ObjKind::PowerClip { .. } | ObjKind::Blend(_) | ObjKind::Symbol(_)) {
            return false;
        }
        match &o.style.fill {
            Fill::Mesh(_) | Fill::Pattern(_) => return true,
            Fill::Gradient(g) if !self.opts.any_fountain => {
                if g.steps > 0 || g.kind == GradientKind::Rectangular {
                    return true;
                }
                if g.kind == GradientKind::Conical && !self.opts.conical_gradients {
                    return true;
                }
                if g.spread != SpreadMode::Pad && !self.opts.repeat_gradients {
                    return true;
                }
                if !self.opts.gradient_alpha && g.stops.iter().any(|s| s.color.a < 255) {
                    return true;
                }
            }
            _ => {}
        }
        matches!(o.style.outline.profile, Some(WidthProfile::Painterly { .. }))
    }

    pub(crate) fn rasterize(&mut self, o: &Object) {
        // (a symbol doesn't know its box)
        let opened = self.doc.has_symbols(o).then(|| self.doc.with_symbols_opened(o));
        let o = opened.as_ref().unwrap_or(o);
        // bitmap effects reach past their object, as far as the renderer lets them
        let mut pad: f64 = 2.0;
        o.walk(&mut |x| {
            if !x.effects.bitmap.is_empty() && !(self.doc.bitmap_no_inflate && matches!(x.kind, ObjKind::Image(_))) {
                let b = x.visual_bounds();
                pad = pad.max((b.width().max(b.height()) * 0.08).max(4.0) + 2.0);
            }
        });
        let b = o.visual_bounds().inflate(pad, pad);
        if b.width() <= 0.0 || b.height() <= 0.0 {
            return;
        }
        let lens = self.lenses_on.and_then(|p| o.shown_lens().map(|l| (p, b.union(seen_through(&l, o, b)))));
        let mut dpi = self.opts.raster_dpi;
        let max_px = 6000.0;
        let long = lens.iter().map(|(_, all)| *all).fold(b, |a, b| a.union(b));
        let long = long.width().max(long.height()) * dpi / 72.0;
        if long > max_px {
            dpi *= max_px / long;
        }
        let s = dpi / 72.0;
        let w = (b.width() * s).ceil().max(1.0) as u32;
        let h = (b.height() * s).ceil().max(1.0) as u32;
        let opts = vector_render::RenderOptions { draw_page: false, printing: self.opts.printing, show_powerclip_frames: false, ..Default::default() };
        let through = lens.and_then(|(page, all)| self.lens(page, o, (b, w, h), all, s, &opts));
        let pm = through.or_else(|| {
            let mut pm = tiny_skia::Pixmap::new(w, h)?;
            let view = Affine::scale(s) * Affine::translate((-b.x0, -b.y0));
            vector_render::Renderer::new().render_objects(self.doc, std::slice::from_ref(o), view, &mut pm, &opts);
            Some(pm)
        });
        let Some(pm) = pm else { return };
        let rect = Rect::new(b.x0, b.y0, b.x0 + w as f64 / s, b.y0 + h as f64 / s);
        self.out.push(Prim::Raster { rect, w, h, rgba: vector_render::pixmap_to_rgba(&pm) });
    }

    /// A lens as page `page` shows it: what is under it, changed. The picture is of the box `b`, `w` by `h`
    /// pixels at `s` pixels a point; what the lens sees is in the box `all`. `None` when the lens isn't among
    /// the page's objects (it is in a symbol, say).
    fn lens(&self, page: usize, o: &Object, (b, w, h): (Rect, u32, u32), all: Rect, s: f64, opts: &vector_render::RenderOptions) -> Option<tiny_skia::Pixmap> {
        let doc = self.doc;
        // what is painted later is not seen, nor what is around something the renderer draws apart
        let mut later = Later { id: o.id, area: all, found: o.id == 0, ids: vec![], around: vec![] };
        for (_, _, l) in doc.layers_on_page(page) {
            l.objects.iter().for_each(|x| later.look(x));
        }
        if !later.found || o.id == 0 {
            return None;
        }
        let opts = vector_render::RenderOptions { hidden: later.ids, ..opts.clone() };
        let px = |v: f64| (v * s - 1e-6).ceil().max(0.0) as u32;
        let (left, top) = (px(b.x0 - all.x0), px(b.y0 - all.y0));
        let mut pm = tiny_skia::Pixmap::new(left + w + px(all.x1 - b.x1), top + h + px(all.y1 - b.y1))?;
        let view = Affine::translate((left as f64, top as f64)) * Affine::scale(s) * Affine::translate((-b.x0, -b.y0));
        let mut r = vector_render::Renderer::new();
        let apart = |a: &Object| a.style.transparency != Transparency::None || a.style.merge != MergeMode::Normal || !a.effects.bitmap.is_empty() || a.effects.bevel.is_some();
        let within = later.around.iter().rev().find_map(|a| match &a.kind {
            ObjKind::PowerClip { frame, contents } if frame.find(o.id).is_none() => Some(std::borrow::Cow::Borrowed(contents.as_slice())),
            _ if apart(a) => {
                let mut a = Object::clone(a);
                (a.style.transparency, a.style.merge) = (Transparency::None, MergeMode::Normal);
                (a.effects.bitmap, a.effects.bevel) = (vec![], None);
                Some(vec![a].into())
            }
            _ => None,
        });
        match within {
            Some(objects) => r.render_objects(doc, &objects, view, &mut pm, &opts),
            None => {
                pm.fill(tiny_skia::Color::WHITE);
                r.render_page(doc, page, view, &mut pm, &opts);
            }
        }
        let mut pm = pm.clone_rect(tiny_skia::IntRect::from_xywh(left as i32, top as i32, w, h)?)?;
        // only where the lens and its outline are
        let black = Outline { color: o.style.outline.color.map(|_| Color::BLACK), ..o.style.outline.clone() };
        let style = Style { fill: Fill::Solid(Color::BLACK), outline: black, even_odd: false, ..Style::default() };
        let shape = Object::new(0, ObjKind::Path(vector_core::path::NodePath::from_bez(&o.world_path())), Affine::IDENTITY, style);
        let mut mask = tiny_skia::Pixmap::new(w, h)?;
        r.render_objects(doc, &[shape], Affine::scale(s) * Affine::translate((-b.x0, -b.y0)), &mut mask, &vector_render::RenderOptions { draw_page: false, ..Default::default() });
        for (p, m) in pm.data_mut().chunks_exact_mut(4).zip(mask.data().chunks_exact(4)) {
            p.iter_mut().for_each(|v| *v = ((*v as u32 * m[3] as u32 + 127) / 255) as u8);
        }
        Some(pm)
    }

    pub fn object(&mut self, o: &Object) {
        if !o.visible || (self.opts.printing && !o.printable) {
            return;
        }
        if self.needs_raster(o) {
            self.rasterize(o);
            return;
        }
        let opacity = o.style.transparency.uniform_opacity();
        let grouped = opacity < 0.999 || o.style.merge != MergeMode::Normal;
        if grouped {
            self.out.push(Prim::BeginGroup { opacity, blend: o.style.merge });
        }
        // vector effects behind the object
        if let Some(b) = &o.effects.block_shadow {
            self.out.push(Prim::Fill { path: b.swept_path(o), paint: Paint::Solid(b.color), even_odd: false });
        }
        let extruded = extrude::faces(o);
        self.faces(extruded.behind);
        if let Some(c) = &o.effects.contour {
            if c.dir == ContourDir::Outside {
                self.contour(o, c);
            }
        }
        match &o.kind {
            ObjKind::Group(children) => {
                for c in children {
                    self.object(c);
                }
                self.inside_contour(o);
            }
            ObjKind::PowerClip { frame, contents } => {
                let (under, over) = vector_core::look::frame_halves(frame);
                self.object(&under);
                // (a clip is a path for the nonzero rule)
                let path = frame.world_path();
                let path = if frame.clips_even_odd() && geom::fill_rules_differ(&path) { geom::boolean(&path, &BezPath::new(), geom::BoolOp::Union, true) } else { path };
                self.out.push(Prim::BeginClip { path });
                for c in contents {
                    self.object(c);
                }
                self.out.push(Prim::EndClip);
                if let Some(over) = &over {
                    self.object(over);
                }
            }
            ObjKind::Blend(b) => {
                for x in b.stacked(&vector_core::object::blend_steps(b, || 0)) {
                    self.object(x);
                }
            }
            ObjKind::Symbol(sid) => {
                if let Some(def) = self.doc.symbols.iter().find(|s| s.id == *sid && !self.symbols.contains(sid)) {
                    self.symbols.push(*sid);
                    for c in &def.objects {
                        let mut c2 = c.clone();
                        c2.apply_transform(o.transform);
                        self.object(&c2);
                    }
                    self.symbols.pop();
                }
            }
            ObjKind::Image(img) => {
                if let Some(data) = self.doc.images.get(&img.image) {
                    let (iw, ih) = (data.width as f64, data.height as f64);
                    let c = img.crop;
                    let cw = (c[2] - c[0]).max(1e-6);
                    let ch = (c[3] - c[1]).max(1e-6);
                    let to_local = Affine::scale_non_uniform(img.w / (cw * iw), img.h / (ch * ih)) * Affine::translate((-c[0] * iw, -c[1] * ih));
                    let clip = o.transform * Rect::new(0.0, 0.0, img.w, img.h).to_path(0.1);
                    if o.effects.warps_geometry() || img.adjust != ImageAdjust::default() {
                        // (the group around it has its transparency and its merge mode)
                        let mut plain = o.clone();
                        (plain.style.transparency, plain.style.merge) = (Transparency::None, MergeMode::Normal);
                        self.rasterize(&plain);
                    } else {
                        self.out.push(Prim::Image { image: img.image, xf: o.transform * to_local, clip: clip.clone() });
                    }
                    // (the outline of a warped bitmap isn't that of its box)
                    if !o.effects.warps_geometry() {
                        self.stroke(o, &clip);
                    }
                }
            }
            ObjKind::Text(t) if self.opts.text_as_text && self.live_text(o, t) => {}
            ObjKind::Text(t) => {
                let lay = text::layout(t);
                let space = vector_render::Renderer::fill_space(o, &BezPath::new());
                let groups = lay.colored_paths();
                // the outline goes over a contour inside the letters: after all of them
                let inside = o.effects.contour.as_ref().is_some_and(|c| c.dir != ContourDir::Outside);
                let mut outlines = vec![];
                for (c, local) in &groups {
                    let wp = o.apply_warps(o.transform * local.clone());
                    if o.style.outline.behind_fill {
                        self.stroke(o, &wp);
                    }
                    let paint = match c {
                        Some(c) => Some(Paint::Solid(*c)),
                        None => self.paint(&o.style.fill, space),
                    };
                    if let Some(p) = paint {
                        self.out.push(Prim::Fill { path: wp.clone(), paint: p, even_odd: false });
                    }
                    if inside {
                        outlines.push(wp);
                    } else if !o.style.outline.behind_fill {
                        self.stroke(o, &wp);
                    }
                }
                self.inside_contour(o);
                for wp in outlines.iter().filter(|_| !o.style.outline.behind_fill) {
                    self.stroke(o, wp);
                }
            }
            ObjKind::Table(t) => self.table(o, t),
            ObjKind::Dimension(d) => {
                let path = o.world_path();
                let mut o2 = o.clone();
                if o2.style.outline.color.is_none() {
                    o2.style.outline.color = Some(Color::BLACK);
                }
                self.stroke(&o2, &path);
                // the value as the renderer places it (the box around it is part of the lines)
                let tp = o.transform * dimension_text(d).path();
                let shape = (!tp.elements().is_empty()).then(|| callout_outline(d, tp.bounding_box())).flatten();
                self.out.push(Prim::Fill { path: tp, paint: Paint::Solid(o2.style.outline.color.unwrap()), even_odd: false });
                if let Some(shape) = shape {
                    self.stroke(&o2, &shape);
                }
            }
            _ => {
                let path = o.world_path();
                let space = vector_render::Renderer::fill_space(o, &path);
                let fill_ok = o.is_closed_shape() || matches!(o.kind, ObjKind::Path(_));
                if o.style.outline.behind_fill {
                    self.stroke(o, &path);
                }
                if fill_ok {
                    if let Some(p) = self.paint(&o.style.fill, space) {
                        self.out.push(Prim::Fill { path: path.clone(), paint: p, even_odd: o.style.even_odd });
                    }
                }
                self.inside_contour(o);
                if !o.style.outline.behind_fill {
                    self.stroke(o, &path);
                }
            }
        }
        self.faces(extruded.front);
        if grouped {
            self.out.push(Prim::EndGroup);
        }
        if let Some(url) = &o.url {
            if !url.is_empty() {
                self.out.push(Prim::Link { rect: o.bounds(), url: url.clone() });
            }
        }
    }

    fn paint(&self, f: &Fill, space: Affine) -> Option<Paint> {
        match f {
            Fill::None => None,
            Fill::Solid(c) => Some(Paint::Solid(*c)),
            // with its second axis in the space, and what the formats lack as plain color stops
            Fill::Gradient(g) => {
                let (g, space) = g.placed(space);
                Some(Paint::Gradient(g.flattened(), space))
            }
            Fill::Pattern(p) => Some(Paint::Solid(p.fg)),
            Fill::Mesh(m) => m.colors.first().map(|c| Paint::Solid(*c)),
        }
    }

    /// Text as text runs; false (nothing written) when it can't be shown the same way as text:
    /// on a path, vertical, warped (envelope, distortion...), rotated characters, filled with
    /// anything but a uniform color, or with a contour between its fill and its outline.
    fn live_text(&mut self, o: &Object, t: &text::TextObj) -> bool {
        if t.on_path.is_some() || t.vertical || o.effects.warps_geometry() || o.effects.contour.as_ref().is_some_and(|c| c.dir != ContourDir::Outside) {
            return false;
        }
        let fill = match &o.style.fill {
            Fill::None => None,
            Fill::Solid(c) => Some(*c),
            _ => return false,
        };
        let lay = text::layout(t);
        // characters turned on their own (character angle) can't be placed as text
        if lay.glyphs.iter().any(|g| g.transform.as_coeffs()[1].abs() > 1e-9) {
            return false;
        }
        let chars: Vec<char> = t.content.chars().collect();
        let mut size_of = std::collections::HashMap::new();
        for g in &lay.glyphs {
            size_of.entry(g.char_index).or_insert(g.size);
        }
        let mut runs: Vec<TextRun> = vec![];
        for line in lay.lines.iter().filter(|l| !l.hidden) {
            let mut cur: Option<TextRun> = None;
            for ci in line.first_char..line.end_char.min(chars.len()) {
                let ch = chars[ci];
                if ch == '\n' || ch == '\r' || ci >= lay.carets.len() {
                    continue;
                }
                let f = t.format_at(ci);
                let ch = f.shown(ch).0;
                let (x, base, _) = lay.carets[ci];
                let run = TextRun {
                    text: String::new(),
                    x: vec![],
                    y: base - f.baseline_shift,
                    font: f.font.clone(),
                    size: *size_of.get(&ci).unwrap_or(&f.size),
                    bold: f.bold,
                    italic: f.italic,
                    underline: f.underline,
                    strike: f.strike,
                    overline: f.overline,
                    fill: f.color.or(fill),
                };
                let same = cur.as_ref().is_some_and(|c| TextRun { text: String::new(), x: vec![], ..c.clone() } == run);
                if !same {
                    runs.extend(cur.take());
                    cur = Some(run);
                }
                let c = cur.as_mut().unwrap();
                c.text.push(ch);
                c.x.push(x + f.char_shift);
            }
            runs.extend(cur.take());
        }
        runs.retain(|r| !r.text.trim().is_empty());
        let ol = &o.style.outline;
        let stroke = ol.color.filter(|_| ol.profile.is_none()).map(|c| (c, StrokeStyle::of(ol, &BezPath::new())));
        self.out.push(Prim::Text { xf: o.transform, runs, stroke, stroke_behind: ol.behind_fill });
        true
    }

    fn stroke(&mut self, o: &Object, path: &BezPath) {
        let ol = &o.style.outline;
        let Some(color) = ol.color else { return };
        if path.elements().is_empty() {
            return;
        }
        if let Some(profile) = &ol.profile {
            let shape = vector_render::variable_width_outline(path, ol.width.max(0.1), profile);
            self.out.push(Prim::Fill { path: shape, paint: Paint::Solid(color), even_odd: false });
            return;
        }
        let closed = o.is_closed_shape();
        let style = StrokeStyle::of(ol, path);
        // (a hairline has no sides)
        if ol.position != OutlinePosition::Center && closed && ol.width > 0.0 {
            let outline = style.area(path, ol.width * 2.0);
            let even_odd = o.style.even_odd && !matches!(o.kind, ObjKind::Text(_));
            let op = if ol.position == OutlinePosition::Inside { geom::BoolOp::Intersect } else { geom::BoolOp::Difference };
            // (each by its own rule: a line covers itself at its corners)
            let outline = if even_odd { geom::simplify_self(&outline) } else { outline };
            let shape = geom::boolean(&outline, path, op, even_odd);
            self.out.push(Prim::Fill { path: shape, paint: Paint::Solid(color), even_odd: false });
        } else {
            self.out.push(Prim::Stroke { path: path.clone(), color, style });
        }
        if ol.start_arrow.is_some() || ol.end_arrow.is_some() {
            for p in arrow_paths(path, ol, &self.doc.arrowheads) {
                self.out.push(p.with_color(color));
            }
        }
    }

    /// Faces of an extrusion, one over the other, as the renderer draws them.
    fn faces(&mut self, faces: Vec<extrude::Face>) {
        for f in faces {
            for (path, paint) in f.fill {
                match paint {
                    extrude::Paint::Solid(c) => {
                        self.out.push(Prim::Fill { path: path.clone(), paint: Paint::Solid(c), even_odd: f.even_odd });
                        if f.seam {
                            self.out.push(Prim::Stroke { path, color: c, style: StrokeStyle::plain(extrude::SEAM, LineJoin::Miter, LineCap::Butt, 4.0) });
                        }
                    }
                    extrude::Paint::Fade([(start, a), (end, b)]) => {
                        let paint = Paint::Gradient(Gradient { start, end, ..Gradient::linear(a, b) }, Affine::IDENTITY);
                        // (a line has one color: the area itself goes past its edges)
                        let past = extrude::SEAM / 2.0;
                        let path = if f.seam { Silhouette::new(&[(path, f.even_odd)], past).offset(past, Corner::Miter(4.0)) } else { path };
                        self.out.push(Prim::Fill { path, paint, even_odd: f.even_odd });
                    }
                }
            }
            if let Some((path, color, width)) = f.line {
                self.out.push(Prim::Stroke { path, color, style: StrokeStyle::plain(width, LineJoin::Round, LineCap::Butt, 4.0) });
            }
        }
    }

    /// A contour to the inside or to the center lies on the object, under its outline.
    fn inside_contour(&mut self, o: &Object) {
        if let Some(c) = o.effects.contour.as_ref().filter(|c| c.dir != ContourDir::Outside) {
            self.contour(o, c);
        }
    }

    fn contour(&mut self, o: &Object, c: &ContourEffect) {
        let join = match c.corner {
            1 => LineJoin::Round,
            2 => LineJoin::Bevel,
            _ => LineJoin::Miter,
        };
        let filled = vector_core::contour::start_fill(o).is_some();
        let line = vector_core::contour::start_outline(o);
        let step = Object::new(0, ObjKind::Path(Default::default()), Affine::IDENTITY, Style::default());
        for (p, f, oc) in contour_rings(o, c) {
            if let Some(paint) = self.paint(&f, vector_render::Renderer::fill_space(&step, &p)).filter(|_| filled) {
                self.out.push(Prim::Fill { path: p.clone(), paint, even_odd: true });
            }
            if let (Some(line), Some(col)) = (line, oc) {
                self.out.push(Prim::Stroke { path: p, color: col, style: StrokeStyle::plain(line.width, join, LineCap::Round, line.miter_limit) });
            }
        }
    }

    fn table(&mut self, o: &Object, t: &TableObj) {
        let xf = o.transform;
        if let Fill::Solid(c) = &o.style.fill {
            self.out.push(Prim::Fill { path: xf * Rect::new(0.0, 0.0, t.width(), t.height()).to_path(0.1), paint: Paint::Solid(*c), even_odd: false });
        }
        for (r, c) in t.anchors() {
            {
                let cell = t.cell(r, c);
                let rc = t.cell_box(r, c);
                if let Some(f) = cell.fill {
                    self.out.push(Prim::Fill { path: xf * rc.to_path(0.1), paint: Paint::Solid(f), even_odd: false });
                }
                if !cell.text.is_empty() {
                    let tr = t.text_rect(r, c);
                    let mut tobj = text::TextObj::paragraph(&cell.text, tr.width().max(1.0), tr.height().max(1.0), t.text_format.clone());
                    tobj.align = text::TextAlign::Left;
                    let lay = text::layout(&tobj);
                    let tp = xf * Affine::translate((tr.x0, tr.y0)) * lay.to_path();
                    self.out.push(Prim::BeginClip { path: xf * rc.to_path(0.1) });
                    self.out.push(Prim::Fill { path: tp, paint: Paint::Solid(t.text_format.color.unwrap_or(Color::BLACK)), even_odd: false });
                    self.out.push(Prim::EndClip);
                }
            }
        }
        // the borders: one grid, or a box around each cell when they are separated
        let bp = match t.spacing {
            Some(_) => t.anchors().into_iter().flat_map(|(r, c)| t.cell_box(r, c).to_path(0.1)).collect(),
            None => t.grid_path(),
        };
        self.out.push(Prim::Stroke { path: xf * bp, color: t.border, style: StrokeStyle::plain(t.border_width, LineJoin::Miter, LineCap::Square, 4.0) });
    }
}

/// The box of what a lens sees, itself in the box `b`.
fn seen_through(l: &LensEffect, o: &Object, b: Rect) -> Rect {
    let from = l.viewpoint.unwrap_or_else(|| o.world_path().bounding_box().center());
    let long = b.width().max(b.height());
    let (w, h) = match l.kind {
        // (one that makes things smaller sees more of them)
        LensKind::Magnify => {
            let k = (1.0 / l.amount.max(0.05)).max(1.0);
            (b.width() * k, b.height() * k)
        }
        LensKind::FishEye => (long, long),
        _ => (b.width(), b.height()),
    };
    Rect::from_center_size(from, (w, h))
}

/// Looks for the object `id` in painting order.
struct Later<'a> {
    id: ObjId,
    /// Only what shows in here matters.
    area: Rect,
    found: bool,
    /// What is painted after it.
    ids: Vec<ObjId>,
    /// What it is in, the outermost first.
    around: Vec<&'a Object>,
}

impl<'a> Later<'a> {
    fn look(&mut self, o: &'a Object) {
        if self.found {
            // (symbols don't know their box)
            let mut symbols = false;
            o.walk(&mut |x| symbols |= matches!(x.kind, ObjKind::Symbol(_)));
            if symbols || self.area.overlaps(o.visual_bounds()) {
                self.ids.push(o.id);
            }
            return;
        }
        if o.id == self.id {
            self.found = true;
            return;
        }
        self.around.push(o);
        o.children().into_iter().for_each(|c| self.look(c));
        if !self.found {
            self.around.pop();
        }
    }
}

struct ArrowPrim {
    path: BezPath,
    stroke: Option<f64>,
}

impl ArrowPrim {
    fn with_color(self, c: Color) -> Prim {
        match self.stroke {
            Some(w) => Prim::Stroke { path: self.path, color: c, style: StrokeStyle::plain(w, LineJoin::Round, LineCap::Round, 4.0) },
            None => Prim::Fill { path: self.path, paint: Paint::Solid(c), even_odd: false },
        }
    }
}

fn arrow_paths(path: &BezPath, ol: &Outline, custom: &[vector_core::style::CustomArrow]) -> Vec<ArrowPrim> {
    let mut out = vec![];
    let w = ol.width.max(0.5);
    let polys = geom::flatten_polylines(path, 0.1);
    let mut ends = vec![];
    if let (Some(a), Some((pts, false))) = (ol.start_arrow, polys.first()) {
        if pts.len() >= 2 {
            ends.push((a, pts[0], pts[0] - pts[1]));
        }
    }
    if let (Some(a), Some((pts, false))) = (ol.end_arrow, polys.last()) {
        let n = pts.len();
        if n >= 2 {
            ends.push((a, pts[n - 1], pts[n - 1] - pts[n - 2]));
        }
    }
    for (kind, tip, dir) in ends {
        let d = dir.normalize();
        if !d.x.is_finite() {
            continue;
        }
        let n = kurbo::Vec2::new(-d.y, d.x);
        let s = (w * 4.0).max(4.0);
        let mut bp = BezPath::new();
        let mut stroke = None;
        match kind {
            ArrowHead::Triangle => {
                bp.move_to(tip + d * (s * 0.3));
                bp.line_to(tip - d * s + n * (s * 0.45));
                bp.line_to(tip - d * s - n * (s * 0.45));
                bp.close_path();
            }
            ArrowHead::OpenTriangle => {
                bp.move_to(tip - d * s + n * (s * 0.45));
                bp.line_to(tip);
                bp.line_to(tip - d * s - n * (s * 0.45));
                stroke = Some(w);
            }
            ArrowHead::Circle => bp = kurbo::Circle::new(tip, s * 0.35).to_path(0.05),
            ArrowHead::Square => {
                let hs = s * 0.3;
                bp.move_to(tip + d * hs + n * hs);
                bp.line_to(tip - d * hs + n * hs);
                bp.line_to(tip - d * hs - n * hs);
                bp.line_to(tip + d * hs - n * hs);
                bp.close_path();
            }
            ArrowHead::Diamond => {
                bp.move_to(tip + d * (s * 0.4));
                bp.line_to(tip + n * (s * 0.3));
                bp.line_to(tip - d * (s * 0.4));
                bp.line_to(tip - n * (s * 0.3));
                bp.close_path();
            }
            ArrowHead::Bar => {
                bp.move_to(tip + n * (s * 0.5));
                bp.line_to(tip - n * (s * 0.5));
                stroke = Some(w);
            }
            ArrowHead::Custom(id) => {
                let Some(ca) = custom.iter().find(|c| c.id == id) else { continue };
                bp = ca.placed(tip, d, w);
                if !ca.filled {
                    stroke = Some(w);
                }
            }
        }
        out.push(ArrowPrim { path: bp, stroke });
    }
    out
}

#[cfg(test)]
mod dimension_tests {
    use super::*;

    /// #179: a callout is exported in its own font size with the shape around its text, which was
    /// only drawn on screen.
    #[test]
    fn callout_shape_and_text_size_are_exported() {
        let doc = Document::default();
        let opts = FlatOptions { raster_dpi: 150.0, conical_gradients: true, repeat_gradients: true, any_fountain: false, gradient_alpha: true, printing: false, text_as_text: false };
        for shape in 0..=3 {
            let d = DimensionObj {
                kind: DimensionKind::Callout,
                points: vec![kurbo::Point::new(100.0, 140.0), kurbo::Point::new(150.0, 100.0), kurbo::Point::new(200.0, 100.0)],
                text: "Note".into(),
                font_size: 30.0,
                callout_shape: shape,
                ..Default::default()
            };
            let mut f = Flattener::new(&doc, opts.clone());
            f.object(&Object::new(1, ObjKind::Dimension(d.clone()), Affine::IDENTITY, Style::default()));
            let ink = dimension_text(&d).path().bounding_box();
            assert!(ink.height() > 15.0, "30 pt: {ink:?}");
            let boxes = |stroked: bool| -> Vec<Rect> {
                let path = |p: &Prim| match p {
                    Prim::Fill { path, .. } if !stroked => Some(path.bounding_box()),
                    Prim::Stroke { path, .. } if stroked => Some(path.bounding_box()),
                    _ => None,
                };
                f.out.iter().filter_map(path).collect()
            };
            assert_eq!(boxes(false), vec![ink]);
            let around = boxes(true).iter().filter(|b| b.contains(ink.origin()) && b.contains(kurbo::Point::new(ink.x1, ink.y1))).count();
            assert_eq!(around, usize::from(shape > 0), "shape {shape}: {:?}", boxes(true));
        }
    }

    /// #150: exports draw the value of a dimension where its text position puts it, and the box
    /// around it and the broken line with the outline, as on screen.
    #[test]
    fn dimension_text_position_is_exported() {
        let doc = Document::default();
        let opts = FlatOptions { raster_dpi: 150.0, conical_gradients: true, repeat_gradients: true, any_fountain: false, gradient_alpha: true, printing: false, text_as_text: false };
        for placement in [TextPlacement::Above, TextPlacement::Through, TextPlacement::Below] {
            for boxed in [false, true] {
                let d = DimensionObj {
                    kind: DimensionKind::Parallel,
                    points: vec![kurbo::Point::new(100.0, 140.0), kurbo::Point::new(300.0, 140.0), kurbo::Point::new(200.0, 100.0)],
                    font_size: 12.0,
                    placement,
                    boxed_text: boxed,
                    ..Default::default()
                };
                let o = Object::new(1, ObjKind::Dimension(d.clone()), Affine::IDENTITY, Style::default());
                let mut f = Flattener::new(&doc, opts.clone());
                f.object(&o);
                let fills: Vec<&BezPath> = f.out.iter().filter_map(|p| if let Prim::Fill { path, .. } = p { Some(path) } else { None }).collect();
                assert_eq!(fills.len(), 1, "{placement:?}: the value");
                let want = dimension_text(&d).path().bounding_box();
                let got = fills[0].bounding_box();
                let same = [(got.x0, want.x0), (got.y0, want.y0), (got.x1, want.x1), (got.y1, want.y1)].iter().all(|(a, b)| (a - b).abs() < 1e-9);
                assert!(same, "{placement:?}: {got:?} != {want:?}");
                // the lines, broken around the value or with the box, are stroked as drawn
                let strokes: Vec<Rect> = f.out.iter().filter_map(|p| if let Prim::Stroke { path, .. } = p { Some(path.bounding_box()) } else { None }).collect();
                assert!(!strokes.is_empty(), "{placement:?}: the lines");
                if boxed {
                    let t = dimension_text(&d);
                    let r = (t.transform * t.clear.unwrap().to_path(0.1)).bounding_box();
                    let all = strokes.iter().skip(1).fold(strokes[0], |a, b| a.union(*b));
                    assert!(all.union(r) == all, "{placement:?}: the box is exported ({all:?}, {r:?})");
                }
            }
        }
    }
}

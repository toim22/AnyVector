//! AnyVector's own pictures for the crosshair and the text beam (#193).
//!
//! Windows draws those two by turning the colors under them into their opposites. The opposite of a
//! middle gray is nearly the same gray, so over a gray desktop, page or field the pointer is gone. The
//! pictures made here are black with a white edge, which shows on any color. The other pointers
//! Windows has are filled and outlined; they stay the system's.
//!
//! The code that chooses a pointer goes on asking egui for an icon. When a frame is done, the picture
//! for the icon it ended up with goes along with it, and where a system can't show pictures, the
//! icon counts (egui-winit sees to that).

use egui::{Context, CursorIcon, CustomCursorImage, FullOutput, RawInput};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shape {
    Cross,
    Beam,
}

/// The pointers with a picture of their own.
fn shape_of(icon: CursorIcon) -> Option<Shape> {
    match icon {
        CursorIcon::Crosshair => Some(Shape::Cross),
        CursorIcon::Text => Some(Shape::Beam),
        _ => None,
    }
}

/// Gives the frames their pictures (`egui::Context::add_plugin`).
#[derive(Default)]
pub struct Pointers {
    /// Those made, by shape and size. They are kept: a window knows a picture it has by its place in memory.
    made: HashMap<(Shape, u32), CustomCursorImage>,
    /// How much larger than usual the system's pointers are, once it was read.
    enlarged: Option<f32>,
}

impl Pointers {
    fn picture(&mut self, shape: Shape, display: f32) -> CustomCursorImage {
        let enlarged = *self.enlarged.get_or_insert_with(enlarged);
        #[cfg(target_os = "linux")]
        let in_pixels = !crate::platform::on_wayland();
        #[cfg(not(target_os = "linux"))]
        let in_pixels = false;
        let scale = total_scale(display, enlarged, in_pixels);
        self.made.entry((shape, (scale * 100.0) as u32)).or_insert_with(|| draw(shape, scale, display)).clone()
    }
}

impl egui::Plugin for Pointers {
    fn debug_name(&self) -> &'static str {
        "pointers"
    }

    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        // back from the system's settings, perhaps with larger pointers
        if input.events.contains(&egui::Event::WindowFocused(true)) {
            self.enlarged = None;
        }
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        let out = &mut output.platform_output;
        if let Some(shape) = shape_of(out.cursor_icon) {
            // the display's scale, without the Size of AnyVector's own interface: as the other pointers
            out.cursor_image = Some(self.picture(shape, ctx.native_pixels_per_point().unwrap_or(1.0)));
        }
    }
}

/// How many pixels a pointer's pixel at 100 % takes, on a display of the scale `display` with the
/// system's pointers `enlarged` times their usual size. X11 has that size `in_pixels` of the
/// display, its scale included.
fn total_scale(display: f32, enlarged: f32, in_pixels: bool) -> f32 {
    if in_pixels {
        display.max(enlarged).max(1.0)
    } else {
        (display * enlarged).max(1.0)
    }
}

/// How much larger than usual the user has the system's pointers: Settings ▸ Accessibility ▸ Mouse
/// pointer and touch in Windows, the pointer size a Linux desktop tells its programs.
fn enlarged() -> f32 {
    #[cfg(windows)]
    let size = base_size().map(|s| s as f32 / 32.0);
    #[cfg(target_os = "linux")]
    let size = std::env::var("XCURSOR_SIZE").ok().and_then(|s| s.trim().parse::<f32>().ok()).map(|s| s / 24.0);
    #[cfg(not(any(windows, target_os = "linux")))]
    let size: Option<f32> = None;
    size.filter(|s| s.is_finite()).unwrap_or(1.0).clamp(1.0, 8.0)
}

/// The size of Windows' pointers at 100 %: 32 pixels, more when they were made larger.
#[cfg(windows)]
fn base_size() -> Option<u32> {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let (mut value, mut size) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, w!(r"Control Panel\Cursors"), w!("CursorBaseSize"), RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&mut size)) }.ok().ok()?;
    Some(value)
}

/// The picture of `shape`, `scale` pixels for one at 100 %: black lines with a white edge all around
/// and the hot spot in the middle.
fn draw(shape: Shape, scale: f32, display: f32) -> CustomCursorImage {
    let px = |v: f32| (v * scale).round() as usize;
    let line = px(1.0);
    // the size of the black part, and its lines as (left, top, right, bottom)
    let (w, h, lines) = match shape {
        Shape::Cross => {
            let arm = px(10.0);
            let long = 2 * arm + line;
            (long, long, vec![(arm, 0, arm + line, long), (0, arm, long, arm + line)])
        }
        Shape::Beam => {
            let (foot, h) = (px(3.0), px(17.0));
            let w = 2 * foot + line;
            (w, h, vec![(foot, 0, foot + line, h), (0, 0, w, line), (0, h - line, w, h)])
        }
    };
    let edge = line;
    // Wayland takes a picture whose size is a multiple of the display's scale only
    let whole = display.ceil().max(1.0) as usize;
    let size = [w, h].map(|n| (n + 2 * edge).next_multiple_of(whole));
    let mut rgba = vec![0u8; size[0] * size[1] * 4];
    let mut fill = |(x0, y0, x1, y1): (usize, usize, usize, usize), color: [u8; 4]| {
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * size[0] + x) * 4;
                rgba[i..i + 4].copy_from_slice(&color);
            }
        }
    };
    for (x0, y0, x1, y1) in &lines {
        fill((*x0, *y0, x1 + 2 * edge, y1 + 2 * edge), [255; 4]);
    }
    for (x0, y0, x1, y1) in &lines {
        fill((x0 + edge, y0 + edge, x1 + edge, y1 + edge), [0, 0, 0, 255]);
    }
    CustomCursorImage { rgba: rgba.into(), size: size.map(|n| n as u16), hotspot: [w, h].map(|n| (edge + n / 2) as u16) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const SCALES: [f32; 7] = [1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 8.0];

    fn pixel(p: &CustomCursorImage, x: i32, y: i32) -> [u8; 4] {
        let [w, h] = p.size.map(|n| n as i32);
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            return [0; 4];
        }
        let i = (y * w + x) as usize * 4;
        p.rgba[i..i + 4].try_into().unwrap()
    }

    /// On any color, the black lines or their white edges are far from it. Turning the colors around, as
    /// Windows does, leaves nothing to see on a middle gray.
    #[test]
    fn pictures_show_on_any_gray() {
        for shape in [Shape::Cross, Shape::Beam] {
            for scale in SCALES {
                let p = draw(shape, scale, scale);
                let [w, h] = p.size.map(|n| n as i32);
                let all: Vec<(i32, i32)> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).collect();
                let black = all.iter().filter(|(x, y)| pixel(&p, *x, *y) == [0, 0, 0, 255]).count();
                let white = all.iter().filter(|(x, y)| pixel(&p, *x, *y) == [255; 4]).count();
                let clear = all.iter().filter(|(x, y)| pixel(&p, *x, *y) == [0; 4]).count();
                // half transparent pixels would need other formats on each system
                assert_eq!(black + white + clear, all.len(), "{shape:?} at {scale}");
                for gray in 0..=255i32 {
                    let seen = (if gray >= 100 { black } else { 0 }) + (if 255 - gray >= 100 { white } else { 0 });
                    assert!(seen as f32 >= 20.0 * scale * scale, "{shape:?} at {scale} over {gray}: {seen} pixels");
                }
                // the white edge goes all around the black lines
                for (x, y) in all.iter().filter(|(x, y)| pixel(&p, *x, *y) == [0, 0, 0, 255]) {
                    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                        assert_eq!(pixel(&p, x + dx, y + dy)[3], 255, "{shape:?} at {scale}: open at ({x}, {y})");
                    }
                }
            }
        }
        // what Windows does with a pixel under its crosshair
        assert!((255 - 128i32 - 128).abs() < 2);
    }

    /// The point a click counts for is the middle of the lines, and the systems take the pictures: X11
    /// and Windows any size, Wayland a multiple of the display's scale.
    #[test]
    fn pictures_fit_the_display() {
        for shape in [Shape::Cross, Shape::Beam] {
            for scale in SCALES {
                let p = draw(shape, scale, scale);
                let [w, h] = p.size.map(|n| n as i32);
                let [x, y] = p.hotspot.map(|n| n as i32);
                assert_eq!(p.rgba.len(), (w * h * 4) as usize);
                assert_eq!((w % scale.ceil() as i32, h % scale.ceil() as i32), (0, 0), "{shape:?} at {scale}: {w} x {h}");
                assert_eq!(pixel(&p, x, y), [0, 0, 0, 255], "{shape:?} at {scale}");
                // as much to the left as to the right, above as below: a line of 2 pixels has its middle between them
                let run = |dx: i32, dy: i32| (0..).take_while(|k| pixel(&p, x + dx * k, y + dy * k)[3] == 255).count() as i32;
                let tall = run(0, -1) + run(0, 1) - 1;
                assert!((run(0, -1) - run(0, 1)).abs() <= 1, "{shape:?} at {scale}");
                assert!((run(-1, 0) - run(1, 0)).abs() <= 1, "{shape:?} at {scale}");
                // 23 and 19 pixels at 100 %, and in proportion
                let want = if shape == Shape::Cross { 23.0 } else { 19.0 } * scale;
                assert!((tall as f32 - want).abs() <= 2.0, "{shape:?} at {scale}: {tall} pixels tall, not {want}");
            }
        }
    }

    /// The system's pointers made larger: AnyVector's grow with them.
    #[test]
    fn enlarged_pointers_are_followed() {
        assert_eq!(total_scale(1.25, 1.0, false), 1.25);
        assert_eq!(total_scale(1.5, 2.0, false), 3.0);
        // X11 counts the display's scale in
        assert_eq!(total_scale(2.0, 2.0, true), 2.0);
        assert_eq!(total_scale(1.0, 1.5, true), 1.5);
        assert!((1.0..=8.0).contains(&enlarged()));
    }

    /// Crosshair and text beam get their pictures, the same ones in every frame, and nothing else
    /// gets one, also right after them.
    #[test]
    fn frames_carry_the_picture_of_their_pointer() {
        let ctx = Context::default();
        ctx.add_plugin(Pointers::default());
        let frame = |icon: CursorIcon| {
            let mut out = ctx.run_ui(RawInput::default(), |ui| ui.ctx().set_cursor_icon(icon));
            out.textures_delta.clear();
            out.platform_output
        };
        let cross = frame(CursorIcon::Crosshair).cursor_image.expect("a crosshair");
        for icon in CursorIcon::ALL {
            let out = frame(icon);
            assert_eq!(out.cursor_icon, icon, "for the systems without pictures");
            let own = matches!(icon, CursorIcon::Crosshair | CursorIcon::Text);
            assert_eq!(out.cursor_image.is_some(), own, "{icon:?}");
        }
        let beam = frame(CursorIcon::Text).cursor_image.expect("a text beam");
        assert_ne!(beam, cross);
        assert!(Arc::ptr_eq(&cross.rgba, &frame(CursorIcon::Crosshair).cursor_image.unwrap().rgba), "made again");
    }

    /// Nothing in the program hides the pointer.
    #[test]
    fn nothing_hides_the_pointer() {
        // in two parts, so that this test doesn't find itself
        let calls = [["CursorIcon", "::None"], ["Cursor", "Visible"], ["Show", "Cursor("], ["set_cursor", "_visible"]].map(|c| c.concat());
        let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")];
        let mut seen = 0;
        while let Some(dir) = dirs.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&p).unwrap();
                    for c in &calls {
                        assert!(!text.contains(c.as_str()), "{} has {c}", p.display());
                    }
                    seen += 1;
                }
            }
        }
        assert!(seen > 100, "{seen} source files");
    }
}

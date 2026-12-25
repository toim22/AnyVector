//! The drawing scale (#180): what a length on the page stands for in the world. A drawing keeps
//! it as one number, `DocSettings::drawing_scale`, the world length of one length on the page:
//! 2 for 1:2, 0.5 for 2:1, 48 for 1/4" = 1'. It is written as CorelDRAW writes it, the page
//! first and the world after it.

use crate::units::{trim_number, Unit};

/// The scales CorelDRAW offers, in its order: the name and the number.
pub const TYPICAL: [(&str, f64); 30] = [
    ("100:1", 0.01),
    ("10:1", 0.1),
    ("8:1", 0.125),
    ("4:1", 0.25),
    ("2:1", 0.5),
    ("1:1", 1.0),
    ("1:2", 2.0),
    ("1:4", 4.0),
    ("1:8", 8.0),
    ("1:10", 10.0),
    ("1:16", 16.0),
    ("1:20", 20.0),
    ("1:30", 30.0),
    ("1:40", 40.0),
    ("1:50", 50.0),
    ("1:100", 100.0),
    ("3\" = 1'", 4.0),
    ("1-1/2\" = 1'", 8.0),
    ("1\" = 1'", 12.0),
    ("3/4\" = 1'", 16.0),
    ("1/2\" = 1'", 24.0),
    ("3/8\" = 1'", 32.0),
    ("1/4\" = 1'", 48.0),
    ("3/16\" = 1'", 64.0),
    ("1/8\" = 1'", 96.0),
    ("3/32\" = 1'", 128.0),
    ("1/16\" = 1'", 192.0),
    ("1/32\" = 1'", 384.0),
    ("1/64\" = 1'", 768.0),
    ("1/128\" = 1'", 1536.0),
];

/// Whether two scales are the same but for rounding.
pub fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs())
}

/// How the scale `n` is written: "1:50", or "2:1" for a drawing larger than life.
pub fn text(n: f64) -> String {
    if n >= 1.0 {
        format!("1:{}", trim_number(n, 4))
    } else {
        format!("{}:1", trim_number(1.0 / n, 4))
    }
}

/// Reads a scale: `1:50`, `2:1`, `1/4" = 1'`, `5 cm = 1 m`, `1/50`, or the n of 1:n alone.
/// `None` for anything else, zero and negative scales included.
pub fn parse(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', ".").replace('：', ":").replace('＝', "=").to_lowercase();
    let n = match t.split_once([':', '=']) {
        Some((page, world)) => {
            let ((p, pu), (w, wu)) = (length(page)?, length(world)?);
            // a side without a unit is in the other side's
            match (pu, wu) {
                (Some(u), None) => w * u / p,
                (None, Some(u)) => w / (p * u),
                _ => w / p,
            }
        }
        // 1/50 is 1:50, not a fiftieth
        None => match t.split_once('/') {
            Some((page, world)) => alone(world)? / alone(page)?,
            None => alone(&t)?,
        },
    };
    (1e-4..=1e8).contains(&n).then_some(n)
}

/// One side of a scale, all of `s`: in points with the size of its last unit, or the bare number.
/// The parts of a length add up (`1'-6"`).
fn length(s: &str) -> Option<(f64, Option<f64>)> {
    let mut rest = s.trim();
    let (mut sum, mut unit) = (0.0, None);
    loop {
        let (n, r) = number(rest)?;
        let r = r.trim_start();
        if r.is_empty() {
            return unit.is_none().then_some((n, None));
        }
        let end = r.find(|c: char| c.is_ascii_digit() || c == '-' || c.is_whitespace()).unwrap_or(r.len());
        let pt = unit_points(&r[..end])?;
        sum += n * pt;
        unit = Some(pt);
        rest = r[end..].trim_start_matches(|c: char| c == '-' || c.is_whitespace());
        if rest.is_empty() {
            return Some((sum, unit));
        }
    }
}

/// The number `s` starts with, whole, decimal or a fraction (`3/8`, `1-1/2`, `1 1/2`), and what
/// follows it.
fn number(s: &str) -> Option<(f64, &str)> {
    let (a, r) = decimal(s)?;
    if let Some((b, r)) = r.strip_prefix('/').and_then(decimal) {
        return (b != 0.0).then_some((a / b, r));
    }
    let fraction = r.strip_prefix(['-', ' ']).and_then(decimal).and_then(|(n, r)| {
        let (d, r) = r.strip_prefix('/').and_then(decimal)?;
        (d != 0.0).then_some((n / d, r))
    });
    Some(fraction.map(|(f, r)| (a + f, r)).unwrap_or((a, r)))
}

/// A decimal number and nothing else.
fn alone(s: &str) -> Option<f64> {
    decimal(s).filter(|(_, rest)| rest.is_empty()).map(|(n, _)| n)
}

fn decimal(s: &str) -> Option<(f64, &str)> {
    let s = s.trim_start();
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    Some((s[..end].parse().ok()?, s[end..].trim_end()))
}

/// The points in one of the unit `s` names.
fn unit_points(s: &str) -> Option<f64> {
    let (u, k) = match s {
        "\"" | "″" | "”" | "''" | "in" | "inch" | "inches" => (Unit::Inches, 1.0),
        "'" | "′" | "’" | "ft" | "foot" | "feet" => (Unit::Feet, 1.0),
        "yd" | "yard" | "yards" => (Unit::Yards, 1.0),
        "mi" | "mile" | "miles" => (Unit::Feet, 5280.0),
        "mm" => (Unit::Millimeters, 1.0),
        "cm" => (Unit::Centimeters, 1.0),
        "m" => (Unit::Meters, 1.0),
        "km" => (Unit::Meters, 1000.0),
        "pt" => (Unit::Points, 1.0),
        "pc" => (Unit::Picas, 1.0),
        _ => return None,
    };
    Some(u.points_per_unit(72.0) * k)
}

/// The spelling of the list for a scale typed another way (`1/4"=1'`).
pub fn typical_name(text: &str) -> Option<&'static str> {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let t = bare(text);
    TYPICAL.iter().map(|(name, _)| *name).find(|name| bare(name) == t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typical_scales_read_back() {
        for (name, n) in TYPICAL {
            assert!(same(parse(name).unwrap(), n), "{name}");
        }
        assert_eq!(TYPICAL.map(|t| t.0)[5..17], ["1:1", "1:2", "1:4", "1:8", "1:10", "1:16", "1:20", "1:30", "1:40", "1:50", "1:100", "3\" = 1'"]);
        assert_eq!(typical_name("1/4\"=1'"), Some("1/4\" = 1'"));
        assert_eq!(typical_name(" 1 : 2 "), Some("1:2"));
        assert_eq!(typical_name("1:3"), None);
    }

    #[test]
    fn a_scale_is_read_as_people_write_it() {
        let ok = |s: &str, n: f64| assert!(parse(s).is_some_and(|x| same(x, n)), "{s}: {:?}", parse(s));
        ok("1:2", 2.0);
        ok(" 1 : 4 ", 4.0);
        ok("2:1", 0.5);
        ok("1:2.5", 2.5);
        ok("1:2,5", 2.5);
        ok("1：50", 50.0);
        ok("3:4", 4.0 / 3.0);
        // the n of 1:n alone, and the fraction architects write
        ok("50", 50.0);
        ok("0.5", 0.5);
        ok("1/50", 50.0);
        // lengths on both sides
        ok("1/4\" = 1'", 48.0);
        ok("1/4\"=1'-0\"", 48.0);
        ok("1-1/2\" = 1'", 8.0);
        ok("1 1/2 in = 1 ft", 8.0);
        ok("1\" = 1' 6\"", 18.0);
        ok("5 cm = 1 m", 20.0);
        ok("1cm:1km", 100_000.0);
        ok("1 in = 1 mile", 63_360.0);
        ok("4.5 mm = 10.6 mm", 10.6 / 4.5);
        // a side without a unit is in the other's
        ok("1 cm = 5", 5.0);
        ok("1 = 5 m", 5.0);
    }

    #[test]
    fn what_is_no_scale_is_refused() {
        for s in ["", "abc", "1:", ":2", "1:0", "0:1", "-2", "1:-2", "5 cm", "1 cm = 3 apples", "1:2:3", "1/0", "1/2/3", "1/0\" = 1'", "nan", "1:1e99", "12 3"] {
            assert_eq!(parse(s), None, "{s:?}");
        }
    }

    #[test]
    fn scales_are_written_page_first() {
        assert_eq!(text(1.0), "1:1");
        assert_eq!(text(48.0), "1:48");
        assert_eq!(text(0.5), "2:1");
        assert_eq!(text(2.5), "1:2.5");
        assert_eq!(text(4.0 / 3.0), "1:1.3333");
        for n in [0.01, 0.125, 1.0, 2.0, 7.5, 100.0, 63_360.0] {
            assert!(same(parse(&text(n)).unwrap(), n), "{n}");
        }
    }
}

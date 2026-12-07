//! Operators and the built-in functions and constants of VBA.

use super::ast::Bin;
use super::value::{format_double, round_even, Res, Value, VbaError};
use std::cell::RefCell;
use std::rc::Rc;

fn num_kind(v: &Value) -> bool {
    matches!(v, Value::Int(_) | Value::Bool(_) | Value::Empty)
}

fn as_int(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        Value::Bool(b) => -(*b as i64),
        _ => 0,
    }
}

/// Binary operators.
pub fn binary(op: Bin, a: &Value, b: &Value) -> Res<Value> {
    use Bin::*;
    Ok(match op {
        Add => match (a, b) {
            (Value::Str(x), Value::Str(y)) => Value::Str(format!("{x}{y}")),
            _ if num_kind(a) && num_kind(b) => Value::Int(as_int(a) + as_int(b)),
            _ => Value::Double(a.to_f64()? + b.to_f64()?),
        },
        Sub => {
            if num_kind(a) && num_kind(b) {
                Value::Int(as_int(a) - as_int(b))
            } else {
                Value::Double(a.to_f64()? - b.to_f64()?)
            }
        }
        Mul => {
            if num_kind(a) && num_kind(b) {
                Value::Int(as_int(a).wrapping_mul(as_int(b)))
            } else {
                Value::Double(a.to_f64()? * b.to_f64()?)
            }
        }
        Div => {
            let d = b.to_f64()?;
            if d == 0.0 {
                return Err(VbaError::new(11, "Division by zero"));
            }
            Value::Double(a.to_f64()? / d)
        }
        IntDiv => {
            let d = b.to_i64()?;
            if d == 0 {
                return Err(VbaError::new(11, "Division by zero"));
            }
            Value::Int(a.to_i64()? / d)
        }
        Mod => {
            let d = b.to_i64()?;
            if d == 0 {
                return Err(VbaError::new(11, "Division by zero"));
            }
            Value::Int(a.to_i64()? % d)
        }
        Pow => Value::Double(a.to_f64()?.powf(b.to_f64()?)),
        Concat => Value::Str(format!("{}{}", a.to_str()?, b.to_str()?)),
        Eq | Ne | Lt | Gt | Le | Ge => Value::Bool(compare(op, a, b)?),
        Is => Value::Bool(match (a, b) {
            (Value::Obj(x), Value::Obj(y)) => x == y,
            (Value::Coll(x), Value::Coll(y)) => Rc::ptr_eq(x, y),
            (Value::Nothing, Value::Nothing) => true,
            _ => false,
        }),
        Like => Value::Bool(like(&a.to_str()?, &b.to_str()?)),
        And | Or | Xor | Eqv | Imp => match (a, b) {
            (Value::Bool(x), Value::Bool(y)) => Value::Bool(match op {
                And => *x && *y,
                Or => *x || *y,
                Xor => x != y,
                Eqv => x == y,
                _ => !*x || *y,
            }),
            _ => {
                let (x, y) = (a.to_i64()?, b.to_i64()?);
                Value::Int(match op {
                    And => x & y,
                    Or => x | y,
                    Xor => x ^ y,
                    Eqv => !(x ^ y),
                    _ => !x | y,
                })
            }
        },
    })
}

/// A comparison (binary: strings compare by their characters).
pub fn compare(op: Bin, a: &Value, b: &Value) -> Res<bool> {
    use std::cmp::Ordering;
    let ord = match (a, b) {
        (Value::Str(x), Value::Str(y)) => x.cmp(y),
        (Value::Obj(x), Value::Obj(y)) => {
            return Ok(match op {
                Bin::Eq => x == y,
                Bin::Ne => x != y,
                _ => return Err(Value::type_mismatch()),
            })
        }
        (Value::Nothing, Value::Nothing) => Ordering::Equal,
        (Value::Obj(_) | Value::Nothing, _) | (_, Value::Obj(_) | Value::Nothing) => return Err(Value::type_mismatch()),
        (Value::Str(x), y) | (y, Value::Str(x)) if !y.is_numeric() && !matches!(y, Value::Empty) => {
            let s = y.to_str()?;
            if matches!(a, Value::Str(_)) {
                x.cmp(&s)
            } else {
                s.cmp(x)
            }
        }
        (Value::Empty, Value::Str(y)) => String::new().cmp(y),
        (Value::Str(x), Value::Empty) => x.cmp(&String::new()),
        _ => a.to_f64()?.partial_cmp(&b.to_f64()?).unwrap_or(Ordering::Equal),
    };
    Ok(match op {
        Bin::Eq => ord == Ordering::Equal,
        Bin::Ne => ord != Ordering::Equal,
        Bin::Lt => ord == Ordering::Less,
        Bin::Gt => ord == Ordering::Greater,
        Bin::Le => ord != Ordering::Greater,
        Bin::Ge => ord != Ordering::Less,
        _ => return Err(Value::type_mismatch()),
    })
}

/// The `Like` operator: `?` one character, `*` any run, `#` a digit, `[abc]` a set.
pub fn like(s: &str, pat: &str) -> bool {
    fn go(s: &[char], p: &[char]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some('*') => (0..=s.len()).any(|i| go(&s[i..], &p[1..])),
            Some('?') => !s.is_empty() && go(&s[1..], &p[1..]),
            Some('#') => s.first().is_some_and(|c| c.is_ascii_digit()) && go(&s[1..], &p[1..]),
            Some('[') => {
                let Some(end) = p.iter().position(|c| *c == ']') else { return false };
                let set = &p[1..end];
                let (neg, set) = if set.first() == Some(&'!') { (true, &set[1..]) } else { (false, set) };
                let Some(&c) = s.first() else { return false };
                let mut hit = false;
                let mut i = 0;
                while i < set.len() {
                    if i + 2 < set.len() && set[i + 1] == '-' {
                        hit |= (set[i]..=set[i + 2]).contains(&c);
                        i += 3;
                    } else {
                        hit |= set[i] == c;
                        i += 1;
                    }
                }
                hit != neg && go(&s[1..], &p[end + 1..])
            }
            Some(&c) => s.first() == Some(&c) && go(&s[1..], &p[1..]),
        }
    }
    go(&s.chars().collect::<Vec<_>>(), &pat.chars().collect::<Vec<_>>())
}

fn arg(a: &[Value], i: usize) -> Res<&Value> {
    a.get(i).ok_or_else(|| VbaError::new(449, "Argument not optional"))
}

fn s(a: &[Value], i: usize) -> Res<String> {
    arg(a, i)?.to_str()
}

fn f(a: &[Value], i: usize) -> Res<f64> {
    arg(a, i)?.to_f64()
}

/// The VBA constants and functions; None if `name` is not one of them.
pub fn call(name: &str, a: &[Value]) -> Option<Res<Value>> {
    let c = |i: i64| Some(Ok(Value::Int(i)));
    let st = |t: &str| Some(Ok(Value::Str(t.to_string())));
    match name {
        // constants
        "vbcrlf" | "vbnewline" => return st("\r\n"),
        "vbcr" => return st("\r"),
        "vblf" => return st("\n"),
        "vbtab" => return st("\t"),
        "vbnullstring" => return st(""),
        "vbokonly" | "vbbinarycompare" | "vbgeneraldate" => return c(0),
        "vbokcancel" | "vbok" | "vbtextcompare" | "vblongdate" => return c(1),
        "vbcancel" | "vbdatabasecompare" => return c(2),
        "vbyesnocancel" => return c(3),
        "vbyesno" => return c(4),
        "vbyes" => return c(6),
        "vbno" => return c(7),
        "vbcritical" => return c(16),
        "vbquestion" => return c(32),
        "vbexclamation" => return c(48),
        "vbinformation" => return c(64),
        "vbdefaultbutton2" => return c(256),
        _ => {}
    }
    let r: Res<Value> = (|| {
        Ok(match name {
            "len" => Value::Int(s(a, 0)?.chars().count() as i64),
            "left" => Value::Str(s(a, 0)?.chars().take(arg(a, 1)?.to_i64()?.max(0) as usize).collect()),
            "right" => {
                let t: Vec<char> = s(a, 0)?.chars().collect();
                let n = (arg(a, 1)?.to_i64()?.max(0) as usize).min(t.len());
                Value::Str(t[t.len() - n..].iter().collect())
            }
            "mid" => {
                let t: Vec<char> = s(a, 0)?.chars().collect();
                let start = (arg(a, 1)?.to_i64()?.max(1) as usize - 1).min(t.len());
                let n = match a.get(2) {
                    Some(v) if !matches!(v, Value::Empty) => v.to_i64()?.max(0) as usize,
                    _ => t.len(),
                };
                Value::Str(t[start..(start + n).min(t.len())].iter().collect())
            }
            "instr" => {
                // InStr([start,] s1, s2 [, compare])
                let (start, i1) = if matches!(arg(a, 0)?, Value::Int(_) | Value::Double(_)) && a.len() >= 3 { (arg(a, 0)?.to_i64()?.max(1) as usize, 1) } else { (1, 0) };
                let (hay, needle) = (s(a, i1)?, s(a, i1 + 1)?);
                let text = a.get(i1 + 2).map(|v| v.to_i64()).transpose()?.unwrap_or(0) == 1;
                let (h, n): (Vec<char>, Vec<char>) = if text { (hay.to_lowercase().chars().collect(), needle.to_lowercase().chars().collect()) } else { (hay.chars().collect(), needle.chars().collect()) };
                if n.is_empty() {
                    return Ok(Value::Int(start as i64));
                }
                let from = start - 1;
                let pos = (from..h.len().saturating_sub(n.len() - 1)).find(|&i| h[i..].starts_with(&n));
                Value::Int(pos.map_or(0, |i| i as i64 + 1))
            }
            "ucase" => Value::Str(s(a, 0)?.to_uppercase()),
            "lcase" => Value::Str(s(a, 0)?.to_lowercase()),
            "trim" => Value::Str(s(a, 0)?.trim().to_string()),
            "ltrim" => Value::Str(s(a, 0)?.trim_start().to_string()),
            "rtrim" => Value::Str(s(a, 0)?.trim_end().to_string()),
            "space" => Value::Str(" ".repeat(arg(a, 0)?.to_i64()?.max(0) as usize)),
            "string" => {
                let n = arg(a, 0)?.to_i64()?.max(0) as usize;
                Value::Str(s(a, 1)?.chars().next().map(|c| c.to_string().repeat(n)).unwrap_or_default())
            }
            "chr" | "chrw" => Value::Str(char::from_u32(arg(a, 0)?.to_i64()? as u32).unwrap_or('?').to_string()),
            "asc" | "ascw" => Value::Int(s(a, 0)?.chars().next().map_or(0, |c| c as i64)),
            "replace" => Value::Str(s(a, 0)?.replace(&s(a, 1)?, &s(a, 2)?)),
            "str" | "cstr" => {
                let v = arg(a, 0)?;
                let t = v.to_str()?;
                // Str puts a space where a sign would be
                Value::Str(if name == "str" && v.is_numeric() && !t.starts_with('-') { format!(" {t}") } else { t })
            }
            "cint" | "clng" | "cbyte" => Value::Int(arg(a, 0)?.to_i64()?),
            "cdbl" | "csng" | "ccur" => Value::Double(f(a, 0)?),
            "cbool" => Value::Bool(arg(a, 0)?.to_bool()?),
            "cvar" => arg(a, 0)?.clone(),
            "val" => {
                let t = s(a, 0)?;
                let t = t.trim_start();
                let end = t.char_indices().take_while(|(i, ch)| ch.is_ascii_digit() || *ch == '.' || (*i == 0 && (*ch == '-' || *ch == '+'))).last().map_or(0, |(i, ch)| i + ch.len_utf8());
                Value::Double(t[..end].parse().unwrap_or(0.0))
            }
            "abs" => match arg(a, 0)? {
                Value::Int(i) => Value::Int(i.abs()),
                v => Value::Double(v.to_f64()?.abs()),
            },
            "sqr" => {
                let x = f(a, 0)?;
                if x < 0.0 {
                    return Err(VbaError::new(5, "Invalid procedure call or argument"));
                }
                Value::Double(x.sqrt())
            }
            "sin" => Value::Double(f(a, 0)?.sin()),
            "cos" => Value::Double(f(a, 0)?.cos()),
            "tan" => Value::Double(f(a, 0)?.tan()),
            "atn" => Value::Double(f(a, 0)?.atan()),
            "exp" => Value::Double(f(a, 0)?.exp()),
            "log" => {
                let x = f(a, 0)?;
                if x <= 0.0 {
                    return Err(VbaError::new(5, "Invalid procedure call or argument"));
                }
                Value::Double(x.ln())
            }
            "int" => Value::Double(f(a, 0)?.floor()),
            "fix" => Value::Double(f(a, 0)?.trunc()),
            "sgn" => Value::Int(f(a, 0)?.signum() as i64 * (f(a, 0)? != 0.0) as i64),
            "round" => {
                let d = a.get(1).map(|v| v.to_i64()).transpose()?.unwrap_or(0).clamp(0, 15) as i32;
                let k = 10f64.powi(d);
                let x = f(a, 0)? * k;
                Value::Double(round_even(x) as f64 / k)
            }
            "isnumeric" => Value::Bool(arg(a, 0)?.is_numeric()),
            "isempty" => Value::Bool(matches!(arg(a, 0)?, Value::Empty)),
            "isnull" => Value::Bool(matches!(arg(a, 0)?, Value::Null)),
            "isobject" => Value::Bool(matches!(arg(a, 0)?, Value::Obj(_) | Value::Nothing | Value::Coll(_))),
            "isarray" => Value::Bool(matches!(arg(a, 0)?, Value::Array(_))),
            "ubound" => match arg(a, 0)? {
                Value::Array(x) => {
                    let x = x.borrow();
                    Value::Int(x.0 + x.1.len() as i64 - 1)
                }
                _ => return Err(Value::type_mismatch()),
            },
            "lbound" => match arg(a, 0)? {
                Value::Array(x) => Value::Int(x.borrow().0),
                _ => return Err(Value::type_mismatch()),
            },
            "array" => Value::Array(Rc::new(RefCell::new((0, a.to_vec())))),
            "split" => {
                let (t, d) = (s(a, 0)?, a.get(1).map(|v| v.to_str()).transpose()?.unwrap_or_else(|| " ".into()));
                let parts: Vec<Value> = if d.is_empty() { vec![Value::Str(t)] } else { t.split(&d).map(|x| Value::Str(x.to_string())).collect() };
                Value::Array(Rc::new(RefCell::new((0, parts))))
            }
            "join" => match arg(a, 0)? {
                Value::Array(x) => {
                    let d = a.get(1).map(|v| v.to_str()).transpose()?.unwrap_or_else(|| " ".into());
                    Value::Str(x.borrow().1.iter().map(|v| v.to_str()).collect::<Res<Vec<_>>>()?.join(&d))
                }
                _ => return Err(Value::type_mismatch()),
            },
            "format" => {
                // only fixed decimals ("0.00"), else the plain text
                let v = arg(a, 0)?;
                match a.get(1).map(|v| v.to_str()).transpose()? {
                    Some(fmt) if fmt.chars().all(|c| c == '0' || c == '#' || c == '.' || c == ',') && v.is_numeric() => {
                        let dec = fmt.split('.').nth(1).map_or(0, |d| d.len());
                        Value::Str(format!("{:.*}", dec, v.to_f64()?))
                    }
                    _ => Value::Str(v.to_str()?),
                }
            }
            "timer" => Value::Double(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() % 86400.0)),
            "typename" => Value::Str(
                match arg(a, 0)? {
                    Value::Empty => "Empty",
                    Value::Null => "Null",
                    Value::Bool(_) => "Boolean",
                    Value::Int(_) => "Long",
                    Value::Double(_) => "Double",
                    Value::Str(_) => "String",
                    Value::Obj(_) => "Object",
                    Value::Nothing => "Nothing",
                    Value::Array(_) => "Variant()",
                    Value::Coll(_) => "Collection",
                }
                .into(),
            ),
            _ => return Err(VbaError::new(35, "not a built-in")),
        })
    })();
    // not a built-in at all
    if let Err(e) = &r {
        if e.number == 35 && e.description == "not a built-in" {
            return None;
        }
    }
    Some(r)
}

#[allow(dead_code)]
fn unused(_: f64) -> String {
    format_double(0.0)
}

//! The values of VBA.

use std::cell::RefCell;
use std::rc::Rc;

/// An object of the host application (CorelDRAW's object model): a handle only the host understands.
pub type Handle = u64;

#[derive(Clone, Debug)]
pub enum Value {
    Empty,
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    Str(String),
    Obj(Handle),
    Nothing,
    /// An array: its lower bound and elements.
    Array(Rc<RefCell<(i64, Vec<Value>)>>),
    /// A VBA `Collection`: 1-based items (shared between the variables that hold it).
    Coll(Rc<RefCell<Vec<Value>>>),
}

/// A VBA run-time error (the number is the one `Err.Number` gives).
#[derive(Clone, Debug, PartialEq)]
pub struct VbaError {
    pub number: i32,
    pub description: String,
    pub line: usize,
}

impl VbaError {
    pub fn new(number: i32, description: impl Into<String>) -> VbaError {
        VbaError { number, description: description.into(), line: 0 }
    }
    /// 438: Object doesn't support this property or method.
    pub fn unsupported(what: &str) -> VbaError {
        VbaError::new(438, format!("Object doesn't support this property or method: {what}"))
    }
}

impl std::fmt::Display for VbaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: error {}: {}", self.line, self.number, self.description)
        } else {
            write!(f, "error {}: {}", self.number, self.description)
        }
    }
}

pub type Res<T> = Result<T, VbaError>;

impl Value {
    pub fn type_mismatch() -> VbaError {
        VbaError::new(13, "Type mismatch")
    }

    pub fn to_f64(&self) -> Res<f64> {
        match self {
            Value::Empty | Value::Null => Ok(0.0),
            Value::Bool(b) => Ok(if *b { -1.0 } else { 0.0 }),
            Value::Int(i) => Ok(*i as f64),
            Value::Double(d) => Ok(*d),
            Value::Str(s) => parse_number(s).ok_or_else(Value::type_mismatch),
            _ => Err(Value::type_mismatch()),
        }
    }

    pub fn to_i64(&self) -> Res<i64> {
        match self {
            Value::Int(i) => Ok(*i),
            v => Ok(round_even(v.to_f64()?)),
        }
    }

    pub fn to_bool(&self) -> Res<bool> {
        match self {
            Value::Bool(b) => Ok(*b),
            Value::Str(s) if s.eq_ignore_ascii_case("true") => Ok(true),
            Value::Str(s) if s.eq_ignore_ascii_case("false") => Ok(false),
            v => Ok(v.to_f64()? != 0.0),
        }
    }

    pub fn to_str(&self) -> Res<String> {
        match self {
            Value::Empty | Value::Null => Ok(String::new()),
            Value::Bool(b) => Ok(if *b { "True" } else { "False" }.into()),
            Value::Int(i) => Ok(i.to_string()),
            Value::Double(d) => Ok(format_double(*d)),
            Value::Str(s) => Ok(s.clone()),
            _ => Err(Value::type_mismatch()),
        }
    }

    pub fn is_nothing(&self) -> bool {
        matches!(self, Value::Nothing)
    }

    pub fn is_numeric(&self) -> bool {
        match self {
            Value::Int(_) | Value::Double(_) | Value::Bool(_) => true,
            Value::Str(s) => parse_number(s).is_some(),
            _ => false,
        }
    }
}

/// Banker's rounding, as VBA's `CInt` and `CLng` do.
pub fn round_even(x: f64) -> i64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        (r - x.signum()) as i64
    } else {
        r as i64
    }
}

/// How VBA writes a Double: no trailing zeros, no exponent for ordinary sizes.
pub fn format_double(d: f64) -> String {
    if d == d.trunc() && d.abs() < 1e15 {
        return format!("{}", d as i64);
    }
    let s = format!("{:.15}", d);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    // 15 significant digits at most, as VBA prints
    let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
    if digits > 15 {
        let v: f64 = format!("{:.14e}", d).parse().unwrap_or(d);
        let t = format!("{v}");
        return t;
    }
    s.to_string()
}

/// `Val`-like strict parse used for conversions (the whole string must be a number).
pub fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("&H").or_else(|| t.strip_prefix("&h")) {
        return i64::from_str_radix(h.trim_end_matches('&'), 16).ok().map(|v| v as f64);
    }
    t.replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite())
}

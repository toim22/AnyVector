//! The tokens of VBA source.

use super::value::{Res, Value, VbaError};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// An identifier or keyword: the text as written.
    Ident(String),
    Num(NumLit),
    Str(String),
    /// An operator or punctuation: + - * / \ ^ & = < > <= >= <> ( ) , . := ! #
    Op(&'static str),
    /// The end of a line.
    Eol,
    /// `:` between statements.
    Colon,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NumLit {
    Int(i64),
    Double(f64),
}

impl NumLit {
    pub fn value(&self) -> Value {
        match self {
            NumLit::Int(i) => Value::Int(*i),
            NumLit::Double(d) => Value::Double(*d),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub line: usize,
    /// white space came before it
    pub space: bool,
}

const OPS: [&str; 17] = ["<=", ">=", "<>", ":=", "+", "-", "*", "/", "\\", "^", "&", "=", "<", ">", "(", ")", ","];

/// Split source into tokens. `Attribute` lines and comments are dropped; `_` continues a line.
pub fn lex(src: &str) -> Res<Vec<Token>> {
    let mut out: Vec<Token> = vec![];
    // join the continued lines (a trailing " _"), keeping the number of the first
    let mut lines: Vec<(usize, String)> = vec![];
    let mut cont: Option<(usize, String)> = None;
    for (i, raw) in src.lines().enumerate() {
        let raw = raw.trim_end_matches('\r');
        let (no, mut text) = cont.take().unwrap_or((i + 1, String::new()));
        text.push_str(raw);
        let t = text.trim_end();
        if t.ends_with(" _") || t == "_" {
            let keep = t.len() - 1;
            text.truncate(keep);
            cont = Some((no, text));
        } else {
            lines.push((no, text));
        }
    }
    if let Some(c) = cont {
        lines.push(c);
    }
    for (line, text) in lines {
        let t = text.trim_start();
        if t.len() >= 9 && t[..9].eq_ignore_ascii_case("attribute") && t[9..].starts_with(' ') {
            continue;
        }
        let cs: Vec<char> = text.chars().collect();
        let mut i = 0;
        let start = out.len();
        while i < cs.len() {
            let c = cs[i];
            let sp = i > 0 && cs[i - 1].is_whitespace();
            if c == ' ' || c == '\t' {
                i += 1;
            } else if c == '\'' {
                break;
            } else if c == '"' {
                let mut s = String::new();
                i += 1;
                loop {
                    match cs.get(i) {
                        None => return Err(VbaError { number: 1, description: "unterminated string".into(), line }),
                        Some('"') if cs.get(i + 1) == Some(&'"') => {
                            s.push('"');
                            i += 2;
                        }
                        Some('"') => {
                            i += 1;
                            break;
                        }
                        Some(&c) => {
                            s.push(c);
                            i += 1;
                        }
                    }
                }
                out.push(Token { tok: Tok::Str(s), line, space: sp });
            } else if c.is_ascii_digit() || (c == '.' && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
                let s0 = i;
                let mut is_float = false;
                while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                    is_float |= cs[i] == '.';
                    i += 1;
                }
                if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == '-' || *d == '+') {
                    is_float = true;
                    i += 2;
                    while i < cs.len() && cs[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                let text: String = cs[s0..i].iter().collect();
                // a type suffix: # ! @ make a Double, % & an integer
                let mut suffix_float = false;
                if i < cs.len() && matches!(cs[i], '#' | '!' | '@') {
                    suffix_float = true;
                    i += 1;
                } else if i < cs.len() && matches!(cs[i], '%' | '&') && !cs.get(i + 1).is_some_and(|d| d.is_alphanumeric()) {
                    i += 1;
                }
                let lit = if is_float || suffix_float {
                    NumLit::Double(text.parse().map_err(|_| VbaError { number: 1, description: format!("bad number {text}"), line })?)
                } else {
                    text.parse::<i64>().map(NumLit::Int).unwrap_or_else(|_| NumLit::Double(text.parse().unwrap_or(0.0)))
                };
                out.push(Token { tok: Tok::Num(lit), line, space: sp });
            } else if c == '&' && cs.get(i + 1).is_some_and(|d| *d == 'H' || *d == 'h') {
                i += 2;
                let s0 = i;
                while i < cs.len() && cs[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let text: String = cs[s0..i].iter().collect();
                let mut v = i64::from_str_radix(&text, 16).unwrap_or(0);
                if i < cs.len() && cs[i] == '&' {
                    i += 1;
                } else if text.len() <= 4 && v > 0x7FFF {
                    v -= 0x10000; // a 16-bit hex literal is a signed Integer
                }
                out.push(Token { tok: Tok::Num(NumLit::Int(v)), line, space: sp });
            } else if c.is_alphabetic() || c == '_' {
                let s0 = i;
                while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                    i += 1;
                }
                let mut word: String = cs[s0..i].iter().collect();
                // a type-declaration suffix on a name (x$, n%) is dropped
                if i < cs.len() && matches!(cs[i], '$' | '%' | '&' | '!' | '#' | '@') && !cs.get(i + 1).is_some_and(|d| d.is_alphanumeric()) {
                    i += 1;
                }
                if word.eq_ignore_ascii_case("rem") && out[start..].is_empty() {
                    break;
                }
                word.shrink_to_fit();
                out.push(Token { tok: Tok::Ident(word), line, space: sp });
            } else if c == '[' {
                // a bracketed name
                let s0 = i + 1;
                while i < cs.len() && cs[i] != ']' {
                    i += 1;
                }
                out.push(Token { tok: Tok::Ident(cs[s0..i.min(cs.len())].iter().collect()), line, space: sp });
                i += 1;
            } else if c == ':' && cs.get(i + 1) != Some(&'=') {
                out.push(Token { tok: Tok::Colon, line, space: sp });
                i += 1;
            } else if c == '.' || c == '!' {
                out.push(Token { tok: Tok::Op(if c == '.' { "." } else { "!" }), line, space: sp });
                i += 1;
            } else if c == '#' {
                // a date literal: skipped as text
                let s0 = i;
                i += 1;
                while i < cs.len() && cs[i] != '#' {
                    i += 1;
                }
                out.push(Token { tok: Tok::Str(cs[s0..(i + 1).min(cs.len())].iter().collect()), line, space: sp });
                i += 1;
            } else {
                let two: String = cs[i..(i + 2).min(cs.len())].iter().collect();
                let op = OPS.iter().find(|o| two.starts_with(**o) && (o.len() == 1 || two == **o));
                match op {
                    Some(o) => {
                        out.push(Token { tok: Tok::Op(o), line, space: sp });
                        i += o.len();
                    }
                    None => return Err(VbaError { number: 1, description: format!("unexpected character '{c}'"), line }),
                }
            }
        }
        out.push(Token { tok: Tok::Eol, line, space: false });
    }
    Ok(out)
}

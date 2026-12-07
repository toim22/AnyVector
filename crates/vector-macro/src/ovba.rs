//! The VBA project inside a macro file ([MS-OVBA]): compressed module streams, the `dir` stream and the
//! obfuscated project settings.

use crate::cfb::Cfb;

/// What kind of module a VBA module is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleKind {
    /// A standard module (`Sub`s and `Function`s).
    Standard,
    /// A class module.
    Class,
    /// A UserForm (its controls are kept in separate streams, which are not read).
    Form,
    /// A document module (`ThisDocument` and the like).
    Document,
}

#[derive(Clone, Debug)]
pub struct Module {
    pub name: String,
    pub kind: ModuleKind,
    pub source: String,
}

/// The project's protection state as its file records it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Protection {
    /// The user locked the project for viewing.
    pub user: bool,
    pub host: bool,
    pub editor: bool,
}

#[derive(Clone, Debug)]
pub struct Project {
    pub modules: Vec<Module>,
    pub protection: Protection,
}

/// The decompression of [MS-OVBA] 2.4.1: a signature byte, then chunks of up to 4096 bytes.
pub fn decompress(b: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || "a module stream is damaged".to_string();
    if b.first() != Some(&1) {
        return Err(bad());
    }
    let mut out: Vec<u8> = vec![];
    let mut p = 1usize;
    while p + 2 <= b.len() {
        let h = u16::from_le_bytes([b[p], b[p + 1]]);
        let end = (p + (h & 0x0FFF) as usize + 3).min(b.len());
        p += 2;
        if h & 0x8000 == 0 {
            out.extend_from_slice(b.get(p..(p + 4096).min(b.len())).ok_or_else(bad)?);
            p += 4096;
            continue;
        }
        let chunk_start = out.len();
        while p < end {
            let flags = b[p];
            p += 1;
            for bit in 0..8 {
                if p >= end {
                    break;
                }
                if flags >> bit & 1 == 0 {
                    out.push(b[p]);
                    p += 1;
                } else {
                    let t = u16::from_le_bytes([*b.get(p).ok_or_else(bad)?, *b.get(p + 1).ok_or_else(bad)?]) as usize;
                    p += 2;
                    let done = out.len() - chunk_start;
                    let bits = if done <= 1 { 4 } else { (usize::BITS - (done - 1).leading_zeros()) as usize }.max(4);
                    let len = (t & (0xFFFF >> bits)) + 3;
                    let off = (t >> (16 - bits)) + 1;
                    if off > done {
                        return Err(bad());
                    }
                    for _ in 0..len {
                        out.push(out[out.len() - off]);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// [MS-OVBA] 2.4.3: the "encryption" of the values in the PROJECT stream (an obfuscation, not a secret).
pub fn decrypt(hex: &str) -> Option<Vec<u8>> {
    let enc: Vec<u8> = hex.as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect::<Option<_>>()?;
    let (&seed, rest) = enc.split_first()?;
    let (&version_enc, rest) = rest.split_first()?;
    let (&key_enc, rest) = rest.split_first()?;
    if seed ^ version_enc != 2 {
        return None;
    }
    let (mut plain1, mut enc1, mut enc2) = (seed ^ key_enc, key_enc, version_enc);
    let mut step = |b: u8| {
        let v = b ^ enc2.wrapping_add(plain1);
        enc2 = enc1;
        enc1 = b;
        plain1 = v;
        v
    };
    let ignored = ((seed & 6) / 2) as usize;
    let mut it = rest.iter().copied();
    for _ in 0..ignored {
        step(it.next()?);
    }
    let mut len = 0usize;
    for i in 0..4 {
        len += (step(it.next()?) as usize) << (8 * i);
    }
    let data: Vec<u8> = it.map(&mut step).collect();
    (data.len() >= len).then(|| data[..len].to_vec())
}

fn cp1252(b: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    b.iter().map(|&c| if (0x80..0xA0).contains(&c) { HIGH[(c - 0x80) as usize] } else { c as char }).collect()
}

/// Read the VBA project of a macro file (a .gms, or any Office file's compound file with a VBA project).
pub fn read_project(file: &[u8]) -> Result<Project, String> {
    let cfb = Cfb::parse(file)?;
    let dir_path = cfb.streams.keys().find(|k| *k == "VBA/dir" || k.ends_with("/VBA/dir")).cloned().ok_or("the file holds no VBA project")?;
    let root = dir_path.trim_end_matches("VBA/dir").to_string();
    let dir = decompress(&cfb.streams[&dir_path])?;
    // the PROJECT stream: which modules are forms or classes, and the protection state
    let project_text = cfb.streams.get(&format!("{root}PROJECT")).map(|b| cp1252(b)).unwrap_or_default();
    let mut protection = Protection::default();
    let (mut forms, mut documents, mut classes) = (vec![], vec![], vec![]);
    for line in project_text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("CMG=") {
            if let Some(d) = decrypt(v.trim_matches('"')) {
                let bits = d.first().copied().unwrap_or(0);
                protection = Protection { user: bits & 1 != 0, host: bits & 2 != 0, editor: bits & 4 != 0 };
            }
        } else if let Some(v) = line.strip_prefix("BaseClass=") {
            forms.push(v.to_string());
        } else if let Some(v) = line.strip_prefix("Document=") {
            documents.push(v.split('/').next().unwrap_or("").to_string());
        } else if let Some(v) = line.strip_prefix("Class=") {
            classes.push(v.to_string());
        }
    }
    // the records of the dir stream: id, size, data
    let mut modules: Vec<(String, String, usize, bool)> = vec![];
    let mut p = 0usize;
    while p + 6 <= dir.len() {
        let id = u16::from_le_bytes([dir[p], dir[p + 1]]);
        let size = u32::from_le_bytes([dir[p + 2], dir[p + 3], dir[p + 4], dir[p + 5]]) as usize;
        p += 6;
        let Some(data) = dir.get(p..p + size) else { break };
        p += size;
        match id {
            0x09 => p += 2,
            0x19 => modules.push((cp1252(data), String::new(), 0, false)),
            0x1A => {
                if let Some(m) = modules.last_mut() {
                    m.1 = cp1252(data);
                }
            }
            0x31 if data.len() == 4 => {
                if let Some(m) = modules.last_mut() {
                    m.2 = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
                }
            }
            0x22 => {
                if let Some(m) = modules.last_mut() {
                    m.3 = true;
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for (name, stream, offset, class_like) in modules {
        let stream = if stream.is_empty() { name.clone() } else { stream };
        let Some(raw) = cfb.streams.get(&format!("{root}VBA/{stream}")) else { continue };
        let source = cp1252(&decompress(raw.get(offset..).ok_or("a module stream is damaged")?)?);
        let kind = if forms.contains(&name) {
            ModuleKind::Form
        } else if documents.contains(&name) {
            ModuleKind::Document
        } else if class_like || classes.contains(&name) {
            ModuleKind::Class
        } else {
            ModuleKind::Standard
        };
        out.push(Module { name, kind, source });
    }
    Ok(Project { modules: out, protection })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_example_of_the_project_protection_state() {
        // [MS-OVBA] 2.3.1.15 / 3: CMG="0705D8E3D8EDDBF1DBF1DBF1DBF1" decrypts to four zero bytes
        assert_eq!(decrypt("0705D8E3D8EDDBF1DBF1DBF1DBF1"), Some(vec![0, 0, 0, 0]));
        // and the password "DPB" of a project without one to the single byte 0
        assert_eq!(decrypt("0E0CD1ECDFF4E7F5E7F5E7"), Some(vec![0]));
    }

    #[test]
    fn decompresses_literals_and_a_copy() {
        // a chunk of the literals "abc" then a copy of 3 back (flag bits: 0,0,0,1)
        let mut c = vec![1u8];
        let body = [0b0000_1000u8, b'a', b'b', b'c', 0x00, 0x00];
        // copy token: 3 bytes done, bits = 4, offset = 3 -> (offset-1) << 12, length 3 -> 0
        let tok: u16 = (3 - 1) << 12;
        let mut chunk = vec![body[0], b'a', b'b', b'c'];
        chunk.extend_from_slice(&tok.to_le_bytes());
        let header = 0x8000u16 | 0x3000 | (chunk.len() as u16 + 2 - 3);
        c.extend_from_slice(&header.to_le_bytes());
        c.extend_from_slice(&chunk);
        assert_eq!(decompress(&c).unwrap(), b"abcabc");
    }
}

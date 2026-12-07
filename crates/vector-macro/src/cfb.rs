//! A reader for Compound File Binary files (the OLE container a .gms macro project is kept in).

use std::collections::BTreeMap;

const FREE: u32 = 0xFFFF_FFFA; // ids from here are markers, not sectors
const NONE: u32 = 0xFFFF_FFFF;

fn u16_at(d: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(d: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?))
}

struct Entry {
    name: String,
    kind: u8,
    left: u32,
    right: u32,
    child: u32,
    start: u32,
    size: u64,
}

/// The streams of a compound file by their path ("VBA/dir").
pub struct Cfb {
    pub streams: BTreeMap<String, Vec<u8>>,
}

/// Where a compound file starts inside `data` (a .gms file has a header of its own before it).
pub fn find_start(data: &[u8]) -> Option<usize> {
    const MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    data.windows(8).position(|w| w == MAGIC)
}

impl Cfb {
    pub fn parse(file: &[u8]) -> Result<Cfb, String> {
        let bad = || "the compound file is damaged".to_string();
        let start = find_start(file).ok_or("not a compound file")?;
        let d = &file[start..];
        let ss = 1usize << u16_at(d, 30).ok_or_else(bad)?;
        let mss = 1usize << u16_at(d, 32).ok_or_else(bad)?;
        if !(512..=4096).contains(&ss) || mss > ss {
            return Err(bad());
        }
        let dir_start = u32_at(d, 48).ok_or_else(bad)?;
        let cutoff = u32_at(d, 56).ok_or_else(bad)? as u64;
        let mini_fat_start = u32_at(d, 60).ok_or_else(bad)?;
        let difat_start = u32_at(d, 68).ok_or_else(bad)?;
        let n_difat = u32_at(d, 72).ok_or_else(bad)?;
        let sector = |n: u32| -> Option<&[u8]> {
            let a = (n as usize + 1).checked_mul(ss)?;
            d.get(a..a + ss)
        };
        // the sectors of the FAT: the first 109 from the header, the rest from the DIFAT chain
        let mut fat_sectors: Vec<u32> = (0..109).filter_map(|i| u32_at(d, 76 + i * 4)).filter(|s| *s < FREE).collect();
        let mut next = difat_start;
        for _ in 0..n_difat {
            if next >= FREE {
                break;
            }
            let s = sector(next).ok_or_else(bad)?;
            let n = ss / 4 - 1;
            fat_sectors.extend((0..n).filter_map(|i| u32_at(s, i * 4)).filter(|s| *s < FREE));
            next = u32_at(s, n * 4).ok_or_else(bad)?;
        }
        let mut fat: Vec<u32> = vec![];
        for s in fat_sectors {
            let b = sector(s).ok_or_else(bad)?;
            fat.extend((0..ss / 4).filter_map(|i| u32_at(b, i * 4)));
        }
        let chain = |mut s: u32| -> Result<Vec<u8>, String> {
            let mut out = vec![];
            let mut guard = 0usize;
            while s < FREE {
                out.extend_from_slice(sector(s).ok_or_else(bad)?);
                s = *fat.get(s as usize).ok_or_else(bad)?;
                guard += 1;
                if guard > fat.len() + 1 {
                    return Err(bad());
                }
            }
            Ok(out)
        };
        let dir = chain(dir_start)?;
        let mut entries = vec![];
        for e in dir.chunks_exact(128) {
            let nl = (u16_at(e, 64).unwrap_or(0) as usize).saturating_sub(2).min(62);
            let name: String = char::decode_utf16(e[..nl].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]))).map(|c| c.unwrap_or('?')).collect();
            let size = if ss >= 4096 { u64::from_le_bytes(e[120..128].try_into().unwrap()) } else { u32_at(e, 120).unwrap_or(0) as u64 };
            entries.push(Entry { name, kind: e[66], left: u32_at(e, 68).unwrap_or(NONE), right: u32_at(e, 72).unwrap_or(NONE), child: u32_at(e, 76).unwrap_or(NONE), start: u32_at(e, 116).unwrap_or(NONE), size });
        }
        let root = entries.first().ok_or_else(bad)?;
        // the mini stream and its FAT hold the streams under the cutoff
        let mini = chain(root.start).unwrap_or_default();
        let mini_fat_bytes = if mini_fat_start < FREE { chain(mini_fat_start)? } else { vec![] };
        let mini_fat: Vec<u32> = mini_fat_bytes.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let read = |e: &Entry| -> Result<Vec<u8>, String> {
            if e.size >= cutoff {
                let mut v = chain(e.start)?;
                v.truncate(e.size as usize);
                Ok(v)
            } else {
                let mut out = vec![];
                let mut s = e.start;
                let mut guard = 0usize;
                while s < FREE {
                    out.extend_from_slice(mini.get(s as usize * mss..(s as usize + 1) * mss).ok_or_else(bad)?);
                    s = *mini_fat.get(s as usize).ok_or_else(bad)?;
                    guard += 1;
                    if guard > mini_fat.len() + 1 {
                        return Err(bad());
                    }
                }
                out.truncate(e.size as usize);
                Ok(out)
            }
        };
        // walk the tree of directory entries (in-order), keeping the path
        let mut streams = BTreeMap::new();
        let mut stack: Vec<(u32, String)> = vec![(root.child, String::new())];
        let mut seen = 0usize;
        while let Some((i, prefix)) = stack.pop() {
            if i == NONE || i as usize >= entries.len() {
                continue;
            }
            seen += 1;
            if seen > entries.len() * 2 {
                return Err(bad());
            }
            let e = &entries[i as usize];
            stack.push((e.left, prefix.clone()));
            stack.push((e.right, prefix.clone()));
            let path = if prefix.is_empty() { e.name.clone() } else { format!("{prefix}/{}", e.name) };
            match e.kind {
                2 => {
                    streams.insert(path, read(e)?);
                }
                1 => stack.push((e.child, path)),
                _ => {}
            }
        }
        Ok(Cfb { streams })
    }
}

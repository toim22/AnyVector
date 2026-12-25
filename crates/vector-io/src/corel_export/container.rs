//! The container of a CorelDRAW X5 drawing: a stream of nested blocks (`content/riffData.cdr`) in a
//! ZIP file.
//!
//! The stream starts with the version and holds two compressed lists: the bitmaps, then the document
//! with its pages. In a compressed list the size a block states is a number: the place of its real
//! size in a table that follows the blocks, compressed as well.

use crate::{IoError, Result};
use std::io::Write;
use vector_core::contour::side_by_side;

/// The file version CorelDRAW X5 writes, which X5 and every later version opens.
pub(crate) const VERSION: u16 = 1500;
/// The media type CorelDRAW gives its zipped drawings.
pub(crate) const MIMETYPE: &str = "application/x-vnd.corel.draw.document+zip";
/// Where the stream is in the ZIP file.
pub(crate) const STREAM: &str = "content/riffData.cdr";

/// A block of the stream.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Block {
    /// An id and its bytes.
    Data([u8; 4], Vec<u8>),
    /// A list of blocks.
    List([u8; 4], Vec<Block>),
    /// A list whose contents are bytes, not blocks (the styles, `stlt`).
    Raw([u8; 4], Vec<u8>),
}

impl Block {
    /// Append the block to a compressed list's stream and its size to the table; the size of a
    /// block comes before those of the blocks in it.
    pub(super) fn put(&self, out: &mut Vec<u8>, sizes: &mut Vec<u32>) {
        let index = sizes.len();
        sizes.push(0);
        let (id, start) = match self {
            Block::Data(id, _) => (id, out.len() + 8),
            _ => (b"LIST", out.len() + 8),
        };
        out.extend(id);
        out.extend((index as u32).to_le_bytes());
        match self {
            Block::Data(_, data) => out.extend(data),
            Block::Raw(id, data) => {
                out.extend(id);
                out.extend(data);
            }
            Block::List(id, blocks) => {
                out.extend(id);
                blocks.iter().for_each(|b| b.put(out, sizes));
            }
        }
        sizes[index] = (out.len() - start) as u32;
        if (out.len() - start) % 2 == 1 {
            out.push(0);
        }
    }
}

/// How much is compressed in one go: the pictures of a drawing can be hundreds of megabytes.
const PIECE: usize = 1 << 20;

/// `CPng`, its version, then a zlib stream, made of pieces that are compressed at the same time.
struct Packer<'a> {
    out: &'a mut Vec<u8>,
    /// What is not compressed yet.
    waiting: Vec<u8>,
    /// How much came in before that, and its checksum (Adler-32).
    len: usize,
    sum: (u64, u64),
}

impl Packer<'_> {
    fn new(out: &mut Vec<u8>, waiting: Vec<u8>) -> Packer<'_> {
        out.extend(b"CPng\x01\x00\x04\x00\x78\x9c");
        Packer { out, waiting, len: 0, sum: (1, 0) }
    }

    /// Compress what is waiting; `last` ends the stream.
    fn pack(&mut self, last: bool) -> Result<()> {
        const M: u64 = 65521;
        let mut pieces: Vec<&[u8]> = self.waiting.chunks(PIECE).collect();
        if pieces.is_empty() {
            pieces.push(&[]);
        }
        let count = pieces.len();
        let pieces: Vec<(&[u8], bool)> = pieces.into_iter().enumerate().map(|(i, p)| (p, last && i + 1 == count)).collect();
        let packed = side_by_side(&pieces, count > 1, |(piece, end)| -> std::io::Result<_> {
            let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
            z.write_all(piece)?;
            let sum = piece.chunks(5000).fold((0, 0), |s, part| {
                let (a, b) = part.iter().fold(s, |(a, b), v| (a + *v as u64, b + a + *v as u64));
                (a % M, b % M)
            });
            // a piece that isn't the last one ends on a whole byte, and the next one doesn't look back into it
            Ok((if *end { z.finish()? } else { z.flush()?; std::mem::take(z.get_mut()) }, sum))
        });
        for ((piece, _), packed) in pieces.iter().zip(packed) {
            let (bytes, (a, b)) = packed?;
            self.out.extend(bytes);
            self.sum = ((self.sum.0 + a) % M, (self.sum.1 + piece.len() as u64 * self.sum.0 + b) % M);
        }
        self.len += self.waiting.len();
        self.waiting.clear();
        Ok(())
    }

    /// End the stream; returns how much came in.
    fn finish(mut self) -> Result<usize> {
        self.pack(true)?;
        self.out.extend((((self.sum.1 << 16) | self.sum.0) as u32).to_be_bytes());
        Ok(self.len)
    }
}

/// The format counts in 32 bits.
fn count(n: usize) -> Result<[u8; 4]> {
    u32::try_from(n).map(u32::to_le_bytes).map_err(|_| IoError::Format("the drawing is too large for a CorelDRAW file".into()))
}

/// Append a compressed list of `blocks`; with `within`, all of them are in a list of that name.
fn compressed_list(within: Option<[u8; 4]>, blocks: impl Iterator<Item = Block>, out: &mut Vec<u8>) -> Result<()> {
    let start = out.len();
    out.extend(b"LIST\0\0\0\0cmpr");
    out.extend([0; 16]);
    let mut sizes = vec![];
    let mut z = Packer::new(out, vec![]);
    if let Some(id) = within {
        Block::List(id, vec![]).put(&mut z.waiting, &mut sizes);
    }
    for b in blocks {
        b.put(&mut z.waiting, &mut sizes);
        if z.waiting.len() > 16 * PIECE {
            z.pack(false)?;
        }
    }
    let data = z.finish()?;
    if within.is_some() {
        sizes[0] = (data - 8) as u32;
    }
    let packed = out.len() - start - 28;
    let table: Vec<u8> = sizes.iter().flat_map(|s| s.to_le_bytes()).collect();
    let table = Packer::new(out, table).finish()?;
    let packed_table = out.len() - start - 28 - packed;
    for (i, n) in [packed, data, packed_table, table].into_iter().enumerate() {
        out[start + 12 + 4 * i..][..4].copy_from_slice(&count(n)?);
    }
    let size = count(out.len() - start - 8)?;
    out[start + 4..start + 8].copy_from_slice(&size);
    if (out.len() - start) % 2 == 1 {
        out.push(0);
    }
    Ok(())
}

/// The stream of a drawing: its bitmaps (`bmp `) and its document (`doc`, the document's list and those of its
/// pages). The blocks are made one by one while they are written.
pub(crate) fn stream(bitmaps: impl Iterator<Item = Block>, doc: impl Iterator<Item = Block>) -> Result<Vec<u8>> {
    let mut out = b"RIFF\0\0\0\0CDRFvrsn\x02\0\0\0".to_vec();
    out.extend(VERSION.to_le_bytes());
    let mut bitmaps = bitmaps.peekable();
    let any = bitmaps.peek().is_some();
    compressed_list(any.then_some(*b"bmpt"), bitmaps, &mut out)?;
    compressed_list(None, doc, &mut out)?;
    let size = count(out.len() - 8)?;
    out[4..8].copy_from_slice(&size);
    Ok(out)
}

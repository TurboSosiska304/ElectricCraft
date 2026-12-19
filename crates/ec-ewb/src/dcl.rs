//! EWB variant of PKWARE Data Compression Library (DCL) blocks.
//!
//! Each 1024-byte document chunk is compressed into one block: a 2-byte header
//! (literal mode, dictionary code) followed by an LSB-first bit stream.

use std::sync::OnceLock;

pub const BLOCK_SIZE: usize = 1024;
pub const END_LENGTH: u16 = 519;

const LEN_LENGTHS: [u8; 16] = [3, 2, 3, 3, 4, 4, 4, 5, 5, 5, 5, 6, 6, 6, 7, 7];
const LEN_START: [u16; 16] = [5, 3, 1, 6, 10, 2, 12, 20, 4, 24, 8, 48, 16, 32, 64, 0];
const LEN_EXTRA: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
const LEN_BASE: [u16; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 14, 22, 38, 70, 134, 262];

const DIST_LENGTHS: [u8; 64] = [
    2, 4, 4, 5, 5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 7, 7, 7, 7, 7, 7, 7, 7, 7,
    7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8, 8,
    8, 8,
];
const DIST_START: [u16; 64] = [
    3, 13, 5, 25, 9, 17, 1, 62, 30, 46, 14, 54, 22, 38, 6, 58, 26, 42, 10, 50, 18, 34, 66, 2,
    124, 60, 92, 28, 108, 44, 76, 12, 116, 52, 84, 20, 100, 36, 68, 4, 120, 56, 88, 24, 104, 40,
    72, 8, 240, 112, 176, 48, 208, 80, 144, 16, 224, 96, 160, 32, 192, 64, 128, 0,
];

struct Tables {
    len_tab: [u8; 256],
    dist_tab: [u8; 256],
}

fn build_table(lengths: &[u8], starts: &[u16], n: usize) -> [u8; 256] {
    let mut tab = [0u8; 256];
    for i in (0..n).rev() {
        let l = lengths[i];
        let mut j = starts[i] as usize;
        while j < 256 {
            tab[j] = i as u8;
            j += 1usize << l;
        }
    }
    tab
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        len_tab: build_table(&LEN_LENGTHS, &LEN_START, 16),
        dist_tab: build_table(&DIST_LENGTHS, &DIST_START, 64),
    })
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    n: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            buf: 0,
            n: 0,
        }
    }

    fn fill(&mut self, need: u32) -> bool {
        while self.n < need {
            if self.pos >= self.data.len() {
                return false;
            }
            self.buf |= (self.data[self.pos] as u32) << self.n;
            self.pos += 1;
            self.n += 8;
        }
        true
    }

    fn peek(&mut self, n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if !self.fill(n) {
            return None;
        }
        Some(self.buf & ((1u32 << n) - 1))
    }

    fn skip(&mut self, n: u32) -> bool {
        if n == 0 {
            return true;
        }
        if !self.fill(n) {
            return false;
        }
        self.buf >>= n;
        self.n -= n;
        true
    }
}

/// Decode one EWB-compressed block into its uncompressed bytes.
pub fn explode_block(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 3 {
        return Err("short DCL block".into());
    }
    let lit_mode = data[0];
    let dict_code = data[1];
    if lit_mode > 1 {
        return Err(format!("invalid literal mode {lit_mode}"));
    }
    if !(4..=6).contains(&dict_code) {
        return Err(format!("invalid dictionary code {dict_code}"));
    }
    let t = tables();
    let mut br = BitReader::new(data, 2);
    let mut out: Vec<u8> = Vec::with_capacity(BLOCK_SIZE);

    loop {
        let Some(flag) = br.peek(1) else { break };
        br.skip(1);
        if flag == 1 {
            let Some(v) = br.peek(8) else { break };
            let sym = t.len_tab[v as usize] as usize;
            if !br.skip(LEN_LENGTHS[sym] as u32) {
                break;
            }
            let extra = LEN_EXTRA[sym] as u32;
            let low = if extra > 0 {
                match br.peek(extra) {
                    Some(v) => {
                        br.skip(extra);
                        v
                    }
                    None => break,
                }
            } else {
                0
            };
            let length = 2 + LEN_BASE[sym] as u32 + low;
            if length == END_LENGTH as u32 {
                break;
            }
            let Some(dv) = br.peek(8) else { break };
            let dsym = t.dist_tab[dv as usize] as usize;
            if !br.skip(DIST_LENGTHS[dsym] as u32) {
                break;
            }
            let nbits = if length == 2 { 2 } else { dict_code as u32 };
            let Some(dlow) = br.peek(nbits) else { break };
            if !br.skip(nbits) {
                break;
            }
            let dist = (((dsym as u32) << nbits) | dlow) as usize + 1;
            if dist > out.len() {
                return Err(format!(
                    "back-reference distance {dist} exceeds output size {}",
                    out.len()
                ));
            }
            for _ in 0..length {
                let b = out[out.len() - dist];
                out.push(b);
            }
        } else {
            let Some(b) = br.peek(8) else { break };
            br.skip(8);
            out.push(b as u8);
        }
    }
    Ok(out)
}

struct BitWriter {
    out: Vec<u8>,
    cur: u8,
    n: u8,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            cur: 0,
            n: 0,
        }
    }
    fn put(&mut self, value: u32, nbits: u32) {
        for i in 0..nbits {
            let bit = ((value >> i) & 1) as u8;
            self.cur |= bit << self.n;
            self.n += 1;
            if self.n == 8 {
                self.out.push(self.cur);
                self.cur = 0;
                self.n = 0;
            }
        }
    }
    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.cur);
        }
        self.out
    }
}

/// Encode a block using literal mode only. Every EWB 5.12 build accepts such
/// blocks; they are just larger than LZ-compressed ones.
pub fn literal_block(data: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::new();
    for &b in data {
        bw.put(0, 1);
        bw.put(b as u32, 8);
    }
    // End-of-block: length symbol 15, 8 extra bits 0xFF.
    bw.put(1, 1);
    bw.put(0, 7);
    bw.put(0xFF, 8);
    let mut out = vec![0u8, 4];
    out.extend(bw.finish());
    out
}

/// Standard reflected CRC-32 (IEEE, poly 0xEDB88320) with init/final XOR.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// EWB checksum: XOR of CRC-32 values of each uncompressed 1024-byte chunk.
pub fn document_checksum(chunks: &[Vec<u8>]) -> u32 {
    chunks.iter().fold(0u32, |acc, c| acc ^ crc32(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_roundtrip() {
        let data: Vec<u8> = (0..1024u32).map(|i| (i * 37 + 11) as u8).collect();
        let block = literal_block(&data);
        assert_eq!(explode_block(&block).unwrap(), data);
    }

    #[test]
    fn empty_block_roundtrip() {
        let block = literal_block(&[]);
        assert_eq!(explode_block(&block).unwrap(), Vec::<u8>::new());
    }
}

//! EWB 5.x container: text header + body for EncryptionType 0, 1 and 2.

use crate::dcl::{crc32, document_checksum, explode_block, literal_block, BLOCK_SIZE};
use crate::EwbError;

const TYPE1_KEY: &[u8; 40] = b"In the Big Inning, the Jays hit a homer\0";
const TYPE1_KEY_MAX_IDX: usize = 0x24; // 36

/// Parsed plaintext header of an `.ewb` file. `raw` preserves the exact bytes
/// (including trailing CRLF) for byte-faithful re-saving.
#[derive(Debug, Clone)]
pub struct Header {
    pub raw: Vec<u8>,
    pub version: String,
    pub charset: String,
    pub description: String,
    pub encryption_type: u8,
    pub vector_graphics: u8,
}

impl Header {
    /// Build a canonical header for a new file.
    pub fn canonical(description: &str, encryption_type: u8) -> Self {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"Electronics Workbench Circuit File\r\n");
        raw.extend_from_slice(b"Version: 5\r\n");
        raw.extend_from_slice(b"Charset: ANSI\r\n");
        raw.extend_from_slice(b"Description: \r\n");
        if description.is_empty() {
            raw.extend_from_slice(b"\"\" \r\n");
        } else {
            for line in description.replace('\r', "").split('\n') {
                raw.extend_from_slice(b"\"");
                raw.extend_from_slice(line.as_bytes());
                raw.extend_from_slice(b"\" \r\n");
            }
        }
        raw.extend_from_slice(b"\r\n");
        raw.extend_from_slice(format!("EncryptionType: {encryption_type}\r\n").as_bytes());
        raw.extend_from_slice(b"UsingVectorGraphics: 0\r\n");
        Self {
            raw,
            version: "5".into(),
            charset: "ANSI".into(),
            description: description.to_string(),
            encryption_type,
            vector_graphics: 0,
        }
    }

    /// Return a copy of this header with the `EncryptionType:` line replaced.
    pub fn with_encryption_type(&self, encryption_type: u8) -> Self {
        let text = latin1_to_string(&self.raw);
        let mut lines: Vec<String> = text.split("\r\n").map(|s| s.to_string()).collect();
        while lines.last().map(|s| s.is_empty()).unwrap_or(false) {
            lines.pop();
        }
        let mut replaced = false;
        for line in &mut lines {
            if line.starts_with("EncryptionType:") && !replaced {
                *line = format!("EncryptionType: {encryption_type}");
                replaced = true;
            }
        }
        if !replaced {
            if let Some(pos) = lines
                .iter()
                .position(|l| l.starts_with("UsingVectorGraphics:"))
            {
                lines.insert(pos, format!("EncryptionType: {encryption_type}"));
            } else {
                lines.push(format!("EncryptionType: {encryption_type}"));
            }
        }
        let mut out = lines.join("\r\n");
        out.push_str("\r\n");
        let mut h = self.clone();
        h.raw = string_to_latin1(&out);
        h.encryption_type = encryption_type;
        h
    }

    /// Parse header fields from raw header bytes and return the parsed header
    /// plus the body offset (after the optional `/` marker).
    pub fn parse(raw: &[u8]) -> Result<(Self, usize), EwbError> {
        if !raw.starts_with(b"Electronics Workbench Circuit File") {
            return Err(EwbError::Container(
                "not an Electronics Workbench circuit file".into(),
            ));
        }
        let mut version = String::new();
        let mut charset = String::new();
        let mut encryption_type: Option<u8> = None;
        let mut vector_graphics = 0u8;
        let mut description_lines: Vec<String> = Vec::new();
        let mut in_description = false;
        let mut header_end: Option<usize> = None;

        // Walk raw byte offsets (not UTF-8 string lengths) so the body offset
        // stays exact for headers with Latin-1 description bytes.
        let mut off = 0usize;
        while off < raw.len() {
            let line_start = off;
            let line_end = match raw[off..].iter().position(|&b| b == b'\n') {
                Some(p) => off + p,
                None => raw.len(),
            };
            off = (line_end + 1).min(raw.len());
            let mut line_bytes = &raw[line_start..line_end];
            if line_bytes.last() == Some(&b'\r') {
                line_bytes = &line_bytes[..line_bytes.len() - 1];
            }
            let line = latin1_to_string(line_bytes);
            if let Some(v) = line.strip_prefix("Version:") {
                version = v.trim().to_string();
            } else if let Some(v) = line.strip_prefix("Charset:") {
                charset = v.trim().to_string();
            } else if line.starts_with("Description:") {
                in_description = true;
            } else if line.starts_with("EncryptionType:") {
                encryption_type = line
                    .split_once(':')
                    .and_then(|(_, v)| v.trim().parse::<u8>().ok());
            } else if line.starts_with("UsingVectorGraphics:") {
                if let Some((_, v)) = line.split_once(':') {
                    vector_graphics = v.trim().parse::<u8>().unwrap_or(0);
                }
                header_end = Some(off);
                break;
            } else if in_description && line.starts_with('"') {
                description_lines.push(parse_quoted_line(&line));
            }
        }
        let header_end = header_end
            .ok_or_else(|| EwbError::Container("incomplete header (no UsingVectorGraphics)".into()))?;
        let encryption_type = encryption_type
            .ok_or_else(|| EwbError::Container("header has no EncryptionType".into()))?;
        let header_raw = raw[..header_end].to_vec();
        let mut body_start = header_end;
        if body_start < raw.len() && raw[body_start] == b'/' && encryption_type != 0 {
            body_start += 1;
        }
        let hdr = Header {
            raw: header_raw,
            version,
            charset,
            description: description_lines.join("\n"),
            encryption_type,
            vector_graphics,
        };
        Ok((hdr, body_start))
    }
}

fn parse_quoted_line(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars();
    let mut in_quote = false;
    while let Some(c) = chars.next() {
        if !in_quote {
            if c == '"' {
                in_quote = true;
            }
            continue;
        }
        match c {
            '"' => break,
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

pub fn latin1_to_string(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

pub fn string_to_latin1(s: &str) -> Vec<u8> {
    s.chars().map(|c| if (c as u32) <= 0xFF { c as u8 } else { b'?' }).collect()
}

/// Result of container decoding.
#[derive(Debug, Clone)]
pub struct DecodedEwb {
    pub header: Header,
    /// Uncompressed `Project_5_1` document bytes.
    pub document: Vec<u8>,
    /// Checksum stored in the file (EncryptionType 2 only).
    pub checksum: Option<u32>,
    /// Checksum computed from the document (EncryptionType 2 only).
    pub computed_checksum: Option<u32>,
    pub checksum_valid: Option<bool>,
}

impl DecodedEwb {
    pub fn text(&self) -> String {
        latin1_to_string(&self.document)
    }
}

/// Decode an `.ewb` container of any supported encryption type.
pub fn decode(raw: &[u8]) -> Result<DecodedEwb, EwbError> {
    let (header, body_start) = Header::parse(raw)?;
    let body = &raw[body_start.min(raw.len())..];
    match header.encryption_type {
        0 => Ok(DecodedEwb {
            header,
            document: body.to_vec(),
            checksum: None,
            computed_checksum: None,
            checksum_valid: None,
        }),
        1 => {
            let document = decode_type1(raw, body)?;
            Ok(DecodedEwb {
                header,
                document,
                checksum: None,
                computed_checksum: None,
                checksum_valid: None,
            })
        }
        2 => {
            let (document, file_crc, computed_crc) = decode_type2(body)?;
            Ok(DecodedEwb {
                header,
                document,
                checksum: Some(file_crc),
                computed_checksum: Some(computed_crc),
                checksum_valid: Some(file_crc == computed_crc),
            })
        }
        other => Err(EwbError::Container(format!(
            "unsupported EncryptionType {other}"
        ))),
    }
}

fn xor_type1_block(buf: &mut [u8], total_file_size: u32) {
    let mut off = 0usize;
    let mut key_idx = 0usize;
    while buf.len().saturating_sub(off) >= 4 {
        let word = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
        let key_word = u32::from_le_bytes([
            TYPE1_KEY[key_idx],
            TYPE1_KEY[key_idx + 1],
            TYPE1_KEY[key_idx + 2],
            TYPE1_KEY[key_idx + 3],
        ]);
        let mixed = word ^ total_file_size ^ key_word;
        buf[off..off + 4].copy_from_slice(&mixed.to_le_bytes());
        key_idx = if key_idx >= TYPE1_KEY_MAX_IDX {
            0
        } else {
            key_idx + 1
        };
        off += 4;
    }
}

fn decode_type1(raw: &[u8], body: &[u8]) -> Result<Vec<u8>, EwbError> {
    let total_size = raw.len() as u32;
    let text = latin1_to_string(body);
    let mut out = Vec::with_capacity(raw.len());
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let bytes = line.as_bytes();
        if bytes.len() % 2 != 0 {
            return Err(EwbError::Container(
                "odd character count in EncryptionType 1 line".into(),
            ));
        }
        let mut buf = Vec::with_capacity(bytes.len() / 2);
        for pair in bytes.chunks_exact(2) {
            let hi = (pair[0].wrapping_sub(b'A')) & 0x0F;
            let lo = (pair[1].wrapping_sub(b'A')) & 0x0F;
            buf.push((hi << 4) | lo);
        }
        xor_type1_block(&mut buf, total_size);
        buf.reverse();
        out.extend_from_slice(&buf);
    }
    Ok(out)
}

fn is_wrap_ws(b: u8) -> bool {
    matches!(b, b'\r' | b'\n')
}

fn decode_type2(body: &[u8]) -> Result<(Vec<u8>, u32, u32), EwbError> {
    let bang = body
        .iter()
        .rposition(|&b| b == b'!')
        .ok_or_else(|| EwbError::Container("missing '!' end-of-stream marker".into()))?;

    let footer: Vec<u8> = body[bang + 1..]
        .iter()
        .copied()
        .filter(|b| !matches!(b, b'\r' | b'\n' | b' ' | b'\t'))
        .collect();
    if footer.len() < 8 {
        return Err(EwbError::Container("truncated CRC footer".into()));
    }
    let crc_hex = std::str::from_utf8(&footer[..8])
        .map_err(|_| EwbError::Container("non-ascii CRC footer".into()))?;
    let file_crc = u32::from_str_radix(crc_hex, 16)
        .map_err(|_| EwbError::Container(format!("bad CRC footer {crc_hex:?}")))?;

    let stream: Vec<u8> = body[..bang]
        .iter()
        .copied()
        .filter(|&b| !is_wrap_ws(b))
        .collect();

    let mut out: Vec<u8> = Vec::new();
    let mut computed_crc = 0u32;
    for chunk in stream.split(|&b| b == b'$') {
        if chunk.is_empty() {
            continue;
        }
        if chunk.len() % 2 != 0 {
            return Err(EwbError::Container(
                "odd character count in encoded block".into(),
            ));
        }
        let mut compressed = Vec::with_capacity(chunk.len() / 2);
        for pair in chunk.chunks_exact(2) {
            let c1 = pair[0];
            let c2 = pair[1];
            if !(0x30..=0x50).contains(&c1)
                || !(0x30..=0x4C).contains(&c2)
                || (c2 - 0x30) % 4 != 0
            {
                return Err(EwbError::Container(format!(
                    "invalid encoded pair {:02x} {:02x}",
                    c1, c2
                )));
            }
            let b = ((c1 - 0x30) << 3).wrapping_add((c2 - 0x30) >> 2);
            compressed.push(b);
        }
        let plain = explode_block(&compressed).map_err(EwbError::Container)?;
        computed_crc ^= crc32(&plain);
        out.extend_from_slice(&plain);
    }
    Ok((out, file_crc, computed_crc))
}

/// Encode a document into an `.ewb` container.
///
/// Only EncryptionType 0 (plaintext) and 2 (literal PKWARE DCL blocks) are
/// produced. Literal blocks are valid but larger than LZ-compressed ones.
pub fn encode_document(
    document: &[u8],
    header: &Header,
    encryption_type: u8,
) -> Result<Vec<u8>, EwbError> {
    let hdr = header.with_encryption_type(encryption_type);
    match encryption_type {
        0 => {
            let mut out = hdr.raw;
            out.extend_from_slice(document);
            Ok(out)
        }
        2 => encode_type2(document, &hdr.raw),
        1 => Err(EwbError::Container(
            "writing EncryptionType 1 is not implemented".into(),
        )),
        other => Err(EwbError::Container(format!(
            "unsupported EncryptionType {other}"
        ))),
    }
}

fn encode_type2(document: &[u8], header_raw: &[u8]) -> Result<Vec<u8>, EwbError> {
    let chunks: Vec<Vec<u8>> = if document.is_empty() {
        vec![Vec::new()]
    } else {
        document.chunks(BLOCK_SIZE).map(|c| c.to_vec()).collect()
    };
    let checksum = document_checksum(&chunks);

    let mut stream: Vec<u8> = Vec::new();
    for chunk in &chunks {
        let compressed = literal_block(chunk);
        for &b in &compressed {
            stream.push((b >> 3) + 0x30);
            stream.push(((b & 7) << 2) + 0x30);
        }
        stream.push(b'$');
    }
    stream.push(b'!');
    stream.extend_from_slice(format!("{checksum:08x}").as_bytes());

    let mut out = Vec::with_capacity(header_raw.len() + stream.len() + stream.len() / 65 + 4);
    out.extend_from_slice(header_raw);
    out.push(b'/');
    let mut col = 0usize;
    for ch in stream {
        out.push(ch);
        col += 1;
        if col == 65 {
            out.push(b'\n');
            col = 0;
        }
    }
    Ok(out)
}

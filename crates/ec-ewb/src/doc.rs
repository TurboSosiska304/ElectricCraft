//! Lossless parser/serializer for the `Project_5_1` tree document.
//!
//! Formatting (trailing spaces, indentation, unknown lines and blocks) is
//! preserved verbatim so untouched documents serialize byte-for-byte.

use crate::container::{latin1_to_string, string_to_latin1};
use crate::EwbError;
use serde::{Deserialize, Serialize};

pub const CRLF: &str = "\r\n";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Block(Block),
    Line(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    /// First line including indentation and trailing space, e.g. `  Comp `.
    pub header: String,
    /// Opening brace line, e.g. `  { `.
    pub open: String,
    pub children: Vec<Node>,
    /// Closing brace line, e.g. `  }`.
    pub close: String,
}

impl Block {
    pub fn name(&self) -> &str {
        self.header.trim()
    }

    pub fn indent(&self) -> usize {
        self.header.len() - self.header.trim_start_matches(' ').len()
    }

    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.children.iter().filter_map(|n| match n {
            Node::Block(b) => Some(b),
            _ => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&Block> {
        self.blocks().find(|b| b.name() == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Block> + 'a {
        self.blocks().filter(move |b| b.name() == name)
    }

    pub fn find(&self, path: &str) -> Option<&Block> {
        let mut node = self;
        for part in path.split('/') {
            node = node.child(part)?;
        }
        Some(node)
    }

    /// Find a direct text line that looks like a field with the given name.
    pub fn field_line(&self, name: &str) -> Option<&str> {
        self.children.iter().find_map(|n| match n {
            Node::Line(l) => {
                let p = parse_field_line(l)?;
                if p.name == name {
                    Some(l.as_str())
                } else {
                    None
                }
            }
            _ => None,
        })
    }

    /// Parse a direct field into a typed value.
    pub fn field(&self, name: &str) -> Option<FieldValue> {
        let line = self.field_line(name)?;
        let p = parse_field_line(line)?;
        if p.typ.is_empty() {
            return Some(FieldValue::Raw(p.raw));
        }
        Some(parse_values(&p.typ, p.count, &p.raw))
    }

    pub fn field_i64(&self, name: &str) -> Option<i64> {
        match self.field(name)? {
            FieldValue::Ints(v) => v.first().copied(),
            _ => None,
        }
    }

    pub fn field_ints(&self, name: &str) -> Option<Vec<i64>> {
        match self.field(name)? {
            FieldValue::Ints(v) => Some(v),
            _ => None,
        }
    }

    pub fn field_f64(&self, name: &str) -> Option<f64> {
        match self.field(name)? {
            FieldValue::Floats(v) => v.first().copied(),
            FieldValue::Ints(v) => v.first().map(|x| *x as f64),
            _ => None,
        }
    }

    pub fn field_floats(&self, name: &str) -> Option<Vec<f64>> {
        match self.field(name)? {
            FieldValue::Floats(v) => Some(v),
            FieldValue::Ints(v) => Some(v.into_iter().map(|x| x as f64).collect()),
            _ => None,
        }
    }

    pub fn field_str(&self, name: &str) -> Option<String> {
        match self.field(name)? {
            FieldValue::Strs(mut v) => Some(if v.is_empty() { String::new() } else { v.remove(0) }),
            FieldValue::Raw(s) => Some(s.trim().to_string()),
            _ => None,
        }
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.header);
        out.push_str(CRLF);
        out.push_str(&self.open);
        for child in &self.children {
            out.push_str(CRLF);
            match child {
                Node::Block(b) => out.push_str(&b.text()),
                Node::Line(l) => out.push_str(l),
            }
        }
        out.push_str(CRLF);
        out.push_str(&self.close);
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    Ints(Vec<i64>),
    Floats(Vec<f64>),
    Strs(Vec<String>),
    Raw(String),
}

#[derive(Debug, Clone)]
pub struct FieldLine {
    pub indent: String,
    pub name: String,
    pub typ: String,
    pub count: usize,
    pub raw: String,
}

/// Parse `<indent><name> <type>[:<count>] <raw>` lines.
pub fn parse_field_line(line: &str) -> Option<FieldLine> {
    let indent_len = line.len() - line.trim_start_matches(' ').len();
    let indent = line[..indent_len].to_string();
    let rest = &line[indent_len..];
    if rest.is_empty() {
        return None;
    }
    let name_end = rest
        .find(|c: char| c.is_whitespace())
        .unwrap_or(rest.len());
    let name = &rest[..name_end];
    if name.is_empty()
        || !name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return None;
    }
    let after_name = &rest[name_end..];
    if after_name.trim().is_empty() {
        return Some(FieldLine {
            indent,
            name: name.to_string(),
            typ: String::new(),
            count: 1,
            raw: String::new(),
        });
    }
    let after_name_trim = after_name.trim_start();
    let type_end = after_name_trim
        .find(|c: char| c.is_whitespace())
        .unwrap_or(after_name_trim.len());
    let type_tok = &after_name_trim[..type_end];
    let (typ, count) = match type_tok.split_once(':') {
        Some((t, c)) => (t.to_string(), c.parse::<usize>().ok()?),
        None => (type_tok.to_string(), 1),
    };
    if typ.is_empty() || !typ.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let raw = after_name_trim[type_end..].trim().to_string();
    Some(FieldLine {
        indent,
        name: name.to_string(),
        typ,
        count,
        raw,
    })
}

pub fn parse_quoted_values(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut val = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => {
                    if let Some(n) = chars.next() {
                        val.push(n);
                    }
                }
                _ => val.push(c),
            }
        }
        out.push(val);
    }
    out
}

pub fn parse_values(typ: &str, count: usize, raw: &str) -> FieldValue {
    match typ {
        "A" | "R" => {
            let mut vals = parse_quoted_values(raw);
            if vals.is_empty() {
                vals.push(String::new());
            }
            if count < vals.len() {
                vals.truncate(count);
            }
            FieldValue::Strs(vals)
        }
        "i" => {
            let v: Vec<i64> = raw
                .split_whitespace()
                .filter_map(|s| s.parse::<i64>().ok())
                .take(count)
                .collect();
            FieldValue::Ints(v)
        }
        "r" => {
            let mut v = Vec::new();
            for s in raw.split_whitespace().take(count) {
                match s.parse::<f64>() {
                    Ok(x) => v.push(x),
                    Err(_) => return FieldValue::Raw(raw.to_string()),
                }
            }
            FieldValue::Floats(v)
        }
        _ => FieldValue::Raw(raw.to_string()),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub root: Block,
    pub tail: Vec<String>,
    /// Leading empty lines before the root block (normally none).
    pub leading: Vec<String>,
}

impl Document {
    pub fn parse(bytes: &[u8]) -> Result<Self, EwbError> {
        let mut text = latin1_to_string(bytes);
        if text.starts_with('\u{feff}') {
            text.remove(0);
        }
        let lines: Vec<String> = text.split(CRLF).map(|s| s.to_string()).collect();
        let mut i = 0usize;
        let mut leading = Vec::new();
        while i < lines.len() && lines[i].is_empty() {
            leading.push(lines[i].clone());
            i += 1;
        }
        let root = parse_block(&lines, &mut i)?;
        let tail = lines[i..].to_vec();
        Ok(Self {
            root,
            tail,
            leading,
        })
    }

    pub fn text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.extend(self.leading.iter().cloned());
        parts.push(self.root.text());
        parts.extend(self.tail.iter().cloned());
        parts.join(CRLF)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        string_to_latin1(&self.text())
    }

    pub fn circuit(&self) -> Option<&Block> {
        self.root.child("Circuit")
    }

    pub fn elements_block(&self) -> Option<&Block> {
        self.circuit()?.child("Elements")
    }

    pub fn wires_block(&self) -> Option<&Block> {
        self.circuit()?.child("Wires")
    }
}

fn parse_block(lines: &[String], i: &mut usize) -> Result<Block, EwbError> {
    if *i + 1 >= lines.len() || lines[*i + 1].trim() != "{" {
        return Err(EwbError::Document(format!(
            "expected block at line {}: {:?}",
            *i,
            lines.get(*i).map(|s| s.as_str()).unwrap_or("<eof>")
        )));
    }
    let header = lines[*i].clone();
    let open = lines[*i + 1].clone();
    *i += 2;
    let mut children = Vec::new();
    loop {
        if *i >= lines.len() {
            return Err(EwbError::Document(format!(
                "unterminated block {:?}",
                header.trim()
            )));
        }
        if lines[*i].trim() == "}" {
            let close = lines[*i].clone();
            *i += 1;
            return Ok(Block {
                header,
                open,
                children,
                close,
            });
        }
        if *i + 1 < lines.len() && lines[*i + 1].trim() == "{" {
            let child = parse_block(lines, i)?;
            children.push(Node::Block(child));
        } else {
            children.push(Node::Line(lines[*i].clone()));
            *i += 1;
        }
    }
}

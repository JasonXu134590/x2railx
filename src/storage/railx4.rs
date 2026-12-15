// SPDX-License-Identifier: GPL-3.0-only
//! Standalone lightweight RAILX/4 single-commit packer & reader for x2railx.
//! Implements the public RAILX/4 container + RXVALUE1 binary value encoding directly
//! without depending on Railability-Core storage modules.

use anyhow::{bail, ensure, Context, Result};
use flate2::{
    read::ZlibDecoder,
    write::ZlibEncoder,
    Compression,
};
use serde_json::{json, Map, Number, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};

const HEADER: &[u8; 16] = b"RAILX\x04\0\0RXVALUE1";
const FOOTER_MAGIC: &[u8; 8] = b"RXCOM004";
const FOOTER_LEN: usize = 48;
const PAGE_LIMIT: usize = 128 * 1024 * 1024;
const FILE_LIMIT: usize = 512 * 1024 * 1024;
const DIRECTORY_LIMIT: usize = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 128;

/// Pack a `railx.project` v4 JSON object into a single-commit RAILX/4 binary container.
pub fn encode(project: &Value) -> Result<Vec<u8>> {
    ensure!(
        project["schema"] == "railx.project" && project["version"] == 4,
        "Expected a version 4 project"
    );
    let fields = project.as_object().context("Expected a project object")?;

    let mut out = HEADER.to_vec();
    let mut layout = Map::new();
    let mut pages = Vec::with_capacity(fields.len());
    let mut digests = Vec::with_capacity(fields.len());
    let mut total_raw = 0usize;

    let mut entries: Vec<(String, &String, &Value)> = fields
        .iter()
        .map(|(k, v)| {
            let pointer = format!("/{}", k.replace('~', "~0").replace('/', "~1"));
            (pointer, k, v)
        })
        .collect();
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));

    for (pointer, name, value) in entries {
        let raw = rxvalue::encode(value)?;
        ensure!(raw.len() <= PAGE_LIMIT, "RAILX page exceeds 128 MiB");
        total_raw += raw.len();
        ensure!(total_raw <= FILE_LIMIT, "RAILX decoded size exceeds 512 MiB");

        let digest = Sha256::digest(&raw);
        let compressed = if raw.len() >= 256 {
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
            enc.write_all(&raw)?;
            enc.finish()?
        } else {
            Vec::new()
        };
        let use_zlib = !compressed.is_empty() && compressed.len() < raw.len();
        let payload = if use_zlib { &compressed } else { &raw };

        pages.push(json!([
            pointer,
            0,
            out.len(),
            payload.len(),
            raw.len(),
            crc32fast::hash(payload),
            u8::from(use_zlib),
            format!("{digest:x}")
        ]));
        layout.insert(name.clone(), json!({ "page": [pointer, 0] }));
        digests.push(digest);
        out.extend_from_slice(payload);
    }

    let layout_val = json!({ "object": layout });
    let mut rev_hash = Sha256::new();
    rev_hash.update(rxvalue::encode(&layout_val)?);
    for digest in digests {
        rev_hash.update(digest);
    }

    let manifest = json!({
        "schema": project["schema"],
        "modelVersion": project["version"],
        "documentId": project["metadata"]["documentId"],
        "name": project["metadata"]["name"],
        "requiredFeatures": project["requiredFeatures"],
        "revision": format!("{:x}", rev_hash.finalize()),
        "counts": {},
        "resources": {}
    });
    let directory = rxvalue::encode(&json!({
        "valueCodec": 1,
        "layout": layout_val,
        "pages": pages,
        "manifest": manifest
    }))?;
    ensure!(directory.len() <= DIRECTORY_LIMIT, "RAILX directory exceeds 32 MiB");
    ensure!(
        out.len() + directory.len() + FOOTER_LEN <= FILE_LIMIT,
        "RAILX file exceeds 512 MiB"
    );

    let dir_offset = out.len() as u64;
    let footer_start = out.len() + directory.len();
    out.extend_from_slice(&directory);
    out.extend_from_slice(FOOTER_MAGIC);
    for field in [dir_offset, directory.len() as u64, 0u64, 1u64] {
        out.extend_from_slice(&field.to_le_bytes());
    }
    out.extend_from_slice(&crc32fast::hash(&directory).to_le_bytes());
    let footer_crc = crc32fast::hash(&out[footer_start..]);
    out.extend_from_slice(&footer_crc.to_le_bytes());
    Ok(out)
}

/// Decode a single-commit RAILX/4 binary container back into a `railx.project` JSON object.
pub fn decode(bytes: &[u8]) -> Result<Value> {
    ensure!(
        bytes.len() >= HEADER.len() + FOOTER_LEN && &bytes[..HEADER.len()] == HEADER,
        "Invalid RAILX/4 header"
    );
    let footer_pos = bytes.len() - FOOTER_LEN;
    let footer = &bytes[footer_pos..];
    ensure!(&footer[..8] == FOOTER_MAGIC, "Invalid RAILX/4 footer magic");
    let expected_footer_crc = u32::from_le_bytes(footer[44..48].try_into().unwrap());
    ensure!(
        crc32fast::hash(&footer[..44]) == expected_footer_crc,
        "RAILX/4 footer CRC mismatch"
    );

    let dir_offset = u64::from_le_bytes(footer[8..16].try_into().unwrap()) as usize;
    let dir_len = u64::from_le_bytes(footer[16..24].try_into().unwrap()) as usize;
    let expected_dir_crc = u32::from_le_bytes(footer[40..44].try_into().unwrap());
    let dir_end = dir_offset.checked_add(dir_len).context("Directory overflow")?;
    ensure!(dir_end <= footer_pos, "Directory out of bounds");
    let dir_bytes = &bytes[dir_offset..dir_end];
    ensure!(
        crc32fast::hash(dir_bytes) == expected_dir_crc,
        "RAILX/4 directory CRC mismatch"
    );

    let directory = rxvalue::decode(dir_bytes)?;
    let page_list = directory["pages"]
        .as_array()
        .context("Missing pages in directory")?;
    let mut page_values: HashMap<String, Value> = HashMap::with_capacity(page_list.len());
    for entry in page_list {
        let arr = entry.as_array().context("Invalid page entry")?;
        let pointer = arr.first().and_then(Value::as_str).context("Missing page path")?;
        let offset = arr.get(2).and_then(Value::as_u64).context("Missing page offset")? as usize;
        let stored_len = arr.get(3).and_then(Value::as_u64).context("Missing page length")? as usize;
        let raw_len = arr.get(4).and_then(Value::as_u64).context("Missing raw length")? as usize;
        let expected_crc = arr.get(5).and_then(Value::as_u64).context("Missing page CRC")? as u32;
        let compressed = arr.get(6).and_then(Value::as_u64).unwrap_or(0) != 0;

        let end = offset.checked_add(stored_len).context("Page range overflow")?;
        ensure!(end <= dir_offset, "Page out of bounds");
        let slice = &bytes[offset..end];
        ensure!(crc32fast::hash(slice) == expected_crc, "Page CRC mismatch");

        let decoded_bytes = if compressed {
            let mut dec = ZlibDecoder::new(slice);
            let mut buf = Vec::with_capacity(raw_len);
            dec.read_to_end(&mut buf)?;
            buf
        } else {
            slice.to_vec()
        };
        ensure!(decoded_bytes.len() == raw_len, "Decoded page length mismatch");
        page_values.insert(pointer.to_owned(), rxvalue::decode(&decoded_bytes)?);
    }

    let layout_obj = directory["layout"]["object"]
        .as_object()
        .context("Missing layout object")?;
    let mut root = Map::with_capacity(layout_obj.len());
    for (name, target) in layout_obj {
        let pointer = target["page"][0]
            .as_str()
            .context("Missing layout page pointer")?;
        let val = page_values
            .remove(pointer)
            .with_context(|| format!("Missing page for {pointer}"))?;
        root.insert(name.clone(), val);
    }
    Ok(Value::Object(root))
}

mod rxvalue {
    use super::*;

    const TAG_NULL: u8 = 0;
    const TAG_FALSE: u8 = 1;
    const TAG_TRUE: u8 = 2;
    const TAG_U64: u8 = 3;
    const TAG_I64: u8 = 4;
    const TAG_F64: u8 = 5;
    const TAG_STR: u8 = 6;
    const TAG_ARRAY: u8 = 7;
    const TAG_OBJECT: u8 = 8;

    pub fn encode(value: &Value) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut intern: HashMap<&str, u64> = HashMap::new();
        write_value(value, &mut out, &mut intern, 0)?;
        Ok(out)
    }

    fn push_varint(mut n: u64, out: &mut Vec<u8>) {
        while n >= 0x80 {
            out.push((n as u8 & 0x7f) | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    }

    fn push_str(s: &str, out: &mut Vec<u8>) {
        push_varint(s.len() as u64, out);
        out.extend_from_slice(s.as_bytes());
    }

    fn write_value<'a>(
        value: &'a Value,
        out: &mut Vec<u8>,
        intern: &mut HashMap<&'a str, u64>,
        depth: usize,
    ) -> Result<()> {
        ensure!(depth <= MAX_DEPTH, "RXVALUE1 nesting exceeds {MAX_DEPTH}");
        match value {
            Value::Null => out.push(TAG_NULL),
            Value::Bool(false) => out.push(TAG_FALSE),
            Value::Bool(true) => out.push(TAG_TRUE),
            Value::Number(num) => {
                if let Some(u) = num.as_u64() {
                    out.push(TAG_U64);
                    push_varint(u, out);
                } else if let Some(i) = num.as_i64() {
                    out.push(TAG_I64);
                    let zigzag = ((i as u64) << 1) ^ ((i >> 63) as u64);
                    push_varint(zigzag, out);
                } else {
                    let f = num.as_f64().context("Non-finite JSON number")?;
                    out.push(TAG_F64);
                    out.extend_from_slice(&f.to_le_bytes());
                }
            }
            Value::String(s) => {
                out.push(TAG_STR);
                push_str(s, out);
            }
            Value::Array(items) => {
                out.push(TAG_ARRAY);
                push_varint(items.len() as u64, out);
                for item in items {
                    write_value(item, out, intern, depth + 1)?;
                }
            }
            Value::Object(map) => {
                out.push(TAG_OBJECT);
                push_varint(map.len() as u64, out);
                for (k, v) in map {
                    if let Some(&id) = intern.get(k.as_str()) {
                        push_varint(id + 1, out);
                    } else {
                        push_varint(0, out);
                        push_str(k, out);
                        let next_id = intern.len() as u64;
                        intern.insert(k.as_str(), next_id);
                    }
                    write_value(v, out, intern, depth + 1)?;
                }
            }
        }
        Ok(())
    }

    pub fn decode(bytes: &[u8]) -> Result<Value> {
        let mut cursor = Cursor {
            bytes,
            pos: 0,
            keys: Vec::new(),
        };
        let value = cursor.read_value(0)?;
        ensure!(cursor.pos == bytes.len(), "Trailing RXVALUE1 bytes");
        Ok(value)
    }

    struct Cursor<'a> {
        bytes: &'a [u8],
        pos: usize,
        keys: Vec<String>,
    }

    impl Cursor<'_> {
        fn take(&mut self, n: usize) -> Result<&[u8]> {
            let end = self.pos.checked_add(n).context("RXVALUE1 offset overflow")?;
            let slice = self.bytes.get(self.pos..end).context("Truncated RXVALUE1 data")?;
            self.pos = end;
            Ok(slice)
        }

        fn read_varint(&mut self) -> Result<u64> {
            let mut val = 0u64;
            for shift in 0..10 {
                let b = self.take(1)?[0];
                ensure!(shift < 9 || b <= 1, "RXVALUE1 varint overflow");
                val |= ((b & 0x7f) as u64) << (shift * 7);
                if b < 0x80 {
                    return Ok(val);
                }
            }
            bail!("RXVALUE1 varint overflow")
        }

        fn read_str(&mut self) -> Result<String> {
            let len = usize::try_from(self.read_varint()?)?;
            let raw = self.take(len)?;
            Ok(std::str::from_utf8(raw)?.to_owned())
        }

        fn read_value(&mut self, depth: usize) -> Result<Value> {
            ensure!(depth <= MAX_DEPTH, "RXVALUE1 nesting exceeds {MAX_DEPTH}");
            match self.take(1)?[0] {
                TAG_NULL => Ok(Value::Null),
                TAG_FALSE => Ok(Value::Bool(false)),
                TAG_TRUE => Ok(Value::Bool(true)),
                TAG_U64 => Ok(Value::Number(Number::from(self.read_varint()?))),
                TAG_I64 => {
                    let z = self.read_varint()?;
                    let i = ((z >> 1) as i64) ^ -((z & 1) as i64);
                    Ok(Value::Number(Number::from(i)))
                }
                TAG_F64 => {
                    let f = f64::from_le_bytes(self.take(8)?.try_into().unwrap());
                    Ok(Value::Number(Number::from_f64(f).context("Invalid f64")?))
                }
                TAG_STR => Ok(Value::String(self.read_str()?)),
                TAG_ARRAY => {
                    let len = usize::try_from(self.read_varint()?)?;
                    let mut out = Vec::with_capacity(len.min(1024));
                    for _ in 0..len {
                        out.push(self.read_value(depth + 1)?);
                    }
                    Ok(Value::Array(out))
                }
                TAG_OBJECT => {
                    let len = usize::try_from(self.read_varint()?)?;
                    let mut map = Map::with_capacity(len.min(1024));
                    for _ in 0..len {
                        let key_ref = self.read_varint()?;
                        let key = if key_ref == 0 {
                            let s = self.read_str()?;
                            self.keys.push(s.clone());
                            s
                        } else {
                            self.keys
                                .get((key_ref - 1) as usize)
                                .context("Invalid RXVALUE1 key reference")?
                                .clone()
                        };
                        let val = self.read_value(depth + 1)?;
                        map.insert(key, val);
                    }
                    Ok(Value::Object(map))
                }
                tag => bail!("Unknown RXVALUE1 tag {tag}"),
            }
        }
    }
}

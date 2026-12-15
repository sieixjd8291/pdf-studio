use crate::whiteboard::{ElementKind, NotebookWorkspace, WhiteboardPage};
use base64::Engine;
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::{BTreeMap, BTreeSet}, io::{Read, Write}};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PageChunkMeta {
    pub hash: String,
    pub updated_at: u64,
    pub byte_len: usize,
    pub assets: BTreeSet<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChunkedNotebookManifest {
    pub schema_version: u8,
    pub updated_at: u64,
    pub metadata: NotebookWorkspace,
    pub page_ids: Vec<String>,
    pub page_hashes: BTreeMap<String, PageChunkMeta>,
    pub tombstones: BTreeMap<String, u64>,
}

pub fn compute_content_hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn is_hash(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn gzip(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data).map_err(|e| e.to_string())?;
    encoder.finish().map_err(|e| e.to_string())
}

pub fn inflate(data: &[u8]) -> Result<Vec<u8>, String> {
    const LIMIT: u64 = 64 << 20;
    let mut out = Vec::new();
    GzDecoder::new(data).take(LIMIT + 1).read_to_end(&mut out).map_err(|e| e.to_string())?;
    if out.len() as u64 > LIMIT { return Err("Whiteboard chunk too large".into()); }
    Ok(out)
}

fn put(mut n: u64, out: &mut Vec<u8>) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

fn get(input: &mut &[u8]) -> Result<u64, String> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let (&b, rest) = input.split_first().ok_or("Short varint")?;
        *input = rest;
        if shift == 63 && b > 1 { break; }
        n |= u64::from(b & 127) << shift;
        if b < 128 { return Ok(n); }
    }
    Err("Invalid varint".into())
}

fn delta(value: i64, last: &mut i64, out: &mut Vec<u8>) {
    let d = value.wrapping_sub(*last);
    put(((d << 1) ^ (d >> 63)) as u64, out);
    *last = value;
}

fn next(input: &mut &[u8], last: &mut i64) -> Result<i64, String> {
    let d = get(input)?;
    *last = last.wrapping_add(((d >> 1) as i64) ^ -((d & 1) as i64));
    Ok(*last)
}

pub fn encode_page_chunk(page: &WhiteboardPage) -> Vec<u8> {
    let mut envelope = page.clone();
    let mut ink = Vec::new();
    for el in &mut envelope.elements {
        if let ElementKind::Freehand { points, pressures } = &mut el.kind {
            put(points.len() as u64, &mut ink);
            put(pressures.len() as u64, &mut ink);
            let (mut x, mut y, mut p) = (0, 0, 0);
            for i in 0..points.len().max(pressures.len()) {
                if let Some([a,b]) = points.get(i) {
                    delta((a * 10.).round() as i64, &mut x, &mut ink);
                    delta((b * 10.).round() as i64, &mut y, &mut ink);
                }
                if let Some(&v) = pressures.get(i) {
                    delta((v.clamp(0.,1.) * 1024.).round() as i64, &mut p, &mut ink);
                }
            }
            points.clear(); pressures.clear();
        }
    }
    let mut out = b"WBPG\x02".to_vec();
    let json = serde_json::to_vec(&envelope).expect("serializable page");
    put(json.len() as u64, &mut out);
    out.extend(json);
    out.extend(ink);
    out
}

pub fn decode_page_chunk(bytes: &[u8]) -> Result<WhiteboardPage, String> {
    let mut input = bytes.strip_prefix(b"WBPG\x02").ok_or("Unsupported page format")?;
    let len = usize::try_from(get(&mut input)?).map_err(|_| "Invalid length")?;
    let (json, mut ink) = input.split_at_checked(len).ok_or("Truncated page")?;
    let mut page: WhiteboardPage = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    for el in &mut page.elements {
        if let ElementKind::Freehand { points, pressures } = &mut el.kind {
            let n = get(&mut ink)?;
            let m = get(&mut ink)?;
            if n.saturating_mul(2).saturating_add(m) > ink.len() as u64 || !points.is_empty() || !pressures.is_empty() { return Err("Invalid ink length".into()); }
            let (mut x, mut y, mut p) = (0, 0, 0);
            for i in 0..n.max(m) {
                if i < n { points.push([next(&mut ink,&mut x)? as f64 / 10., next(&mut ink,&mut y)? as f64 / 10.]); }
                if i < m {
                    let v = next(&mut ink,&mut p)?;
                    if !(0..=1024).contains(&v) { return Err("Invalid pressure".into()); }
                    pressures.push(v as f64 / 1024.);
                }
            }
        }
    }
    if !ink.is_empty() { return Err("Extra page bytes".into()); }
    Ok(page)
}

pub fn extract_inline_assets(page: &mut WhiteboardPage) -> Vec<(String, Vec<u8>, String)> {
    let mut assets = BTreeMap::new();
    let mut extract = |url: &str| -> Option<String> {
        let (header, body) = url.strip_prefix("data:")?.split_once(',')?;
        let mime = header.strip_suffix(";base64")?.split(';').next()?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(body).ok()?;
        if bytes.is_empty() { return None; }
        let hash = compute_content_hash(&bytes);
        assets.insert(hash.clone(), (bytes, mime.to_owned()));
        Some(hash)
    };
    for el in &mut page.elements {
        match &mut el.kind {
            ElementKind::Image { data_url, asset_id, .. } => {
                if let Some(id) = extract(data_url) { *asset_id = Some(id); data_url.clear(); }
            }
            ElementKind::PdfDocument { pages, cover_asset_id, .. } => {
                for (i,url) in pages.iter_mut().enumerate() {
                    if let Some(id) = extract(url) {
                        if i == 0 { *cover_asset_id = Some(id.clone()); }
                        *url = format!("wb:{id}");
                    }
                }
                if pages.len() == 1 && pages[0].starts_with("wb:") { pages.clear(); }
            }
            _ => {}
        }
    }
    assets.into_iter().map(|(id,(bytes,mime))| (id,bytes,mime)).collect()
}

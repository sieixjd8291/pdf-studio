//! WBPG v2: length-prefixed JSON metadata followed by binary ink in element order.
use crate::whiteboard::{
    ElementKind, NotebookFolder, NotebookWorkspace, QuickNoteRecord, WhiteboardNotebook,
    WhiteboardPage,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};

const HEADER: &[u8] = b"WBPG\x02";
const MAX_FRAME: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageChunkMeta {
    /// SHA-256 of the uncompressed WBPG frame, independent of compression settings.
    pub hash: String,
    pub updated_at: u64,
    pub byte_len: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub assets: BTreeMap<String, String>, // hash -> MIME type
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotebookEntry {
    #[serde(flatten)]
    pub metadata: WhiteboardNotebook,
    pub page_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tombstone {
    pub page_id: String,
    pub deleted_at: u64,
    pub original_notebook_id: Option<String>,
    pub original_notebook_name: Option<String>,
    pub original_folder_id: Option<String>,
    pub original_folder_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkedNotebookManifest {
    pub schema_version: u32,
    pub updated_at: u64,
    pub folders: Vec<NotebookFolder>,
    pub notebooks: Vec<NotebookEntry>,
    /// Global order includes drafts, loose pages and quick notes.
    pub page_ids: Vec<String>,
    pub page_hashes: BTreeMap<String, PageChunkMeta>,
    pub tombstones: Vec<Tombstone>,
    pub quick_notes: Vec<QuickNoteRecord>,
    pub active_page_id: Option<String>,
    pub view_mode: bool,
    pub zen_mode: bool,
    pub extensions: BTreeMap<String, serde_json::Value>,
}

impl ChunkedNotebookManifest {
    pub fn from_workspace(
        ws: &NotebookWorkspace,
        mut page_hashes: BTreeMap<String, PageChunkMeta>,
    ) -> Result<Self, String> {
        let mut by_notebook: BTreeMap<&str, Vec<&WhiteboardPage>> = BTreeMap::new();
        let mut referenced = BTreeMap::new();
        for page in ws.pages.iter().chain(ws.deleted_pages.iter().map(|d| &d.page)) {
            let meta = page_hashes.remove(&page.id)
                .ok_or_else(|| format!("Missing or duplicate chunk: {}", page.id))?;
            referenced.insert(page.id.clone(), meta);
        }
        for page in &ws.pages {
            if let Some(id) = page.notebook_id.as_deref() {
                by_notebook.entry(id).or_default().push(page);
            }
        }
        let notebooks = ws.notebooks.iter().map(|book| {
            let mut pages = by_notebook.remove(book.id.as_str()).unwrap_or_default();
            pages.sort_by_key(|p| p.order);
            NotebookEntry {
                metadata: book.clone(),
                page_ids: pages.into_iter().map(|p| p.id.clone()).collect(),
            }
        }).collect();
        Ok(Self {
            schema_version: 2,
            updated_at: ws.updated_at,
            folders: ws.folders.clone(),
            notebooks,
            page_ids: ws.pages.iter().map(|p| p.id.clone()).collect(),
            page_hashes: referenced,
            tombstones: ws.deleted_pages.iter().map(|d| Tombstone {
                page_id: d.page.id.clone(),
                deleted_at: d.deleted_at,
                original_notebook_id: d.original_notebook_id.clone(),
                original_notebook_name: d.original_notebook_name.clone(),
                original_folder_id: d.original_folder_id.clone(),
                original_folder_name: d.original_folder_name.clone(),
            }).collect(),
            quick_notes: ws.quick_notes.clone(),
            active_page_id: ws.active_page_id.clone(),
            view_mode: ws.view_mode,
            zen_mode: ws.zen_mode,
            extensions: ws.extensions.clone(),
        })
    }
}

pub fn compute_content_hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn put(mut value: u64, out: &mut Vec<u8>) {
    while value >= 128 {
        out.push(value as u8 | 128);
        value >>= 7;
    }
    out.push(value as u8);
}

fn take(input: &mut &[u8]) -> Result<u64, String> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = input.split_first().ok_or("Truncated WBPG varint")?;
        *input = rest;
        if shift == 63 && byte > 1 {
            return Err("WBPG varint overflow".into());
        }
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Ok(value);
        }
    }
    Err("Invalid WBPG varint".into())
}

fn length(input: &mut &[u8]) -> Result<usize, String> {
    usize::try_from(take(input)?).map_err(|_| "WBPG length overflow".into())
}

fn write_delta(value: i64, previous: &mut i64, out: &mut Vec<u8>) {
    let delta = value.wrapping_sub(*previous);
    put(((delta << 1) ^ (delta >> 63)) as u64, out);
    *previous = value;
}

fn read_delta(input: &mut &[u8], previous: &mut i64) -> Result<i64, String> {
    let n = take(input)?;
    let delta = (n >> 1) as i64 ^ -((n & 1) as i64);
    *previous = previous.wrapping_add(delta);
    Ok(*previous)
}

pub fn encode_page_chunk(page: &WhiteboardPage) -> Vec<u8> {
    let mut metadata = page.clone();
    let mut ink = Vec::new();
    for element in &mut metadata.elements {
        if let ElementKind::Freehand { points, pressures } = &mut element.kind {
            // Independent lengths preserve missing and partial pressure samples.
            put(points.len() as u64, &mut ink);
            put(pressures.len() as u64, &mut ink);
            let (mut x, mut y, mut p) = (0, 0, 0);
            for [a, b] in points.drain(..) {
                write_delta((a * 10.0).round() as i64, &mut x, &mut ink);
                write_delta((b * 10.0).round() as i64, &mut y, &mut ink);
            }
            for pressure in pressures.drain(..) {
                let sample = (pressure.clamp(0.0, 1.0) * 1024.0).round() as u16;
                write_delta(i64::from(sample), &mut p, &mut ink);
            }
        }
    }
    let json = serde_json::to_vec(&metadata).expect("serializable whiteboard metadata");
    let mut frame = Vec::with_capacity(HEADER.len() + 10 + json.len() + ink.len());
    frame.extend_from_slice(HEADER);
    put(json.len() as u64, &mut frame);
    frame.extend_from_slice(&json);
    frame.extend_from_slice(&ink);
    frame
}

pub fn decode_page_chunk(frame: &[u8]) -> Result<WhiteboardPage, String> {
    if frame.len() > MAX_FRAME {
        return Err("Page exceeds WBPG size limit".into());
    }
    let mut input = frame.strip_prefix(HEADER).ok_or("Unsupported WBPG header")?;
    let len = length(&mut input)?;
    let json = input.get(..len).ok_or("Truncated WBPG metadata")?;
    let mut page: WhiteboardPage = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    input = &input[len..];
    for element in &mut page.elements {
        if let ElementKind::Freehand { points, pressures } = &mut element.kind {
            let count = length(&mut input)?;
            let samples = length(&mut input)?;
            if !points.is_empty() || !pressures.is_empty()
                || count > input.len() / 2 || samples > input.len() - count * 2
            {
                return Err("Invalid WBPG stroke lengths".into());
            }
            let (mut x, mut y, mut p) = (0, 0, 0);
            for _ in 0..count {
                points.push([
                    read_delta(&mut input, &mut x)? as f64 / 10.0,
                    read_delta(&mut input, &mut y)? as f64 / 10.0,
                ]);
            }
            for _ in 0..samples {
                let sample = read_delta(&mut input, &mut p)?;
                if !(0..=1024).contains(&sample) {
                    return Err("Invalid WBPG pressure".into());
                }
                pressures.push(sample as f64 / 1024.0);
            }
        }
    }
    if !input.is_empty() {
        return Err("Trailing WBPG data".into());
    }
    Ok(page)
}

pub fn compress_page(page: &WhiteboardPage) -> Result<(PageChunkMeta, Vec<u8>), String> {
    let frame = encode_page_chunk(page);
    if frame.len() > MAX_FRAME {
        return Err("Page exceeds WBPG size limit".into());
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&frame).map_err(|e| e.to_string())?;
    let bytes = encoder.finish().map_err(|e| e.to_string())?;
    let meta = PageChunkMeta {
        hash: compute_content_hash(&frame),
        byte_len: bytes.len() as u64,
        updated_at: page.updated_at,
        assets: page_asset_refs(page),
    };
    Ok((meta, bytes))
}

pub fn decompress_page(id: &str, meta: &PageChunkMeta, bytes: &[u8]) -> Result<WhiteboardPage, String> {
    if meta.byte_len != bytes.len() as u64 {
        return Err("Page length mismatch".into());
    }
    let mut frame = Vec::new();
    GzDecoder::new(bytes).take(MAX_FRAME as u64 + 1)
        .read_to_end(&mut frame).map_err(|e| e.to_string())?;
    if frame.len() > MAX_FRAME || compute_content_hash(&frame) != meta.hash {
        return Err("Page hash mismatch".into());
    }
    let page = decode_page_chunk(&frame)?;
    if page.id != id || page.updated_at != meta.updated_at || page_asset_refs(&page).keys().ne(meta.assets.keys()) {
        return Err("Page metadata mismatch".into());
    }
    Ok(page)
}

// Storage-only URLs preserve existing cloud asset IDs and PDF page indices.
pub fn is_asset_hash(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn page_asset_refs(page: &WhiteboardPage) -> BTreeMap<String, String> {
    let mut refs = BTreeMap::new();
    for element in &page.elements {
        let mut include = |id: &Option<String>, mime: &str| {
            if let Some(hash) = id.as_deref().filter(|id| is_asset_hash(id)) {
                refs.insert(hash.to_owned(), mime.to_owned());
            }
        };
        match &element.kind {
            ElementKind::Image { asset_id, .. } => include(asset_id, "image/*"),
            ElementKind::PdfDocument { asset_id, cover_asset_id, .. } => {
                include(asset_id, "application/pdf");
                include(cover_asset_id, "image/*");
            }
            ElementKind::FileCard { asset_id, mime, .. } => include(asset_id, mime),
            _ => {}
        }
    }
    for element in &page.elements {
        let urls = match &element.kind {
            ElementKind::Image { data_url, .. } => std::slice::from_ref(data_url),
            ElementKind::PdfDocument { pages, .. } => pages.as_slice(),
            _ => continue,
        };
        for url in urls {
            if let Some((hash, mime)) = asset_reference(url) {
                refs.insert(hash.to_owned(), mime.to_owned());
            }
        }
    }
    refs
}

pub fn asset_reference(url: &str) -> Option<(&str, &str)> {
    let (hash, mime) = url.strip_prefix("wb-asset:")?.split_once(';')?;
    (is_asset_hash(hash) && valid_mime(mime))
        .then_some((hash, mime))
}

/// Restore a storage reference only after verifying the cached bytes.
pub fn hydrate_asset_url(reference: &str, bytes: &[u8]) -> Result<String, String> {
    let (hash, mime) = asset_reference(reference).ok_or("Invalid asset reference")?;
    if compute_content_hash(bytes) != hash {
        return Err("Whiteboard asset hash mismatch".into());
    }
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

fn valid_mime(mime: &str) -> bool {
    (mime.starts_with("image/") || mime == "application/pdf")
        && mime.bytes().all(|b| b.is_ascii_alphanumeric() || b"/.-+".contains(&b))
}

/// Operate on a storage copy, not the live canvas. Leave unsupported URLs intact.
pub fn extract_inline_assets(page: &mut WhiteboardPage) -> Vec<(String, Vec<u8>, String)> {
    let mut assets = BTreeMap::new();
    for element in &mut page.elements {
        let urls = match &mut element.kind {
            ElementKind::Image { data_url, .. } => std::slice::from_mut(data_url),
            ElementKind::PdfDocument { pages, .. } => pages.as_mut_slice(),
            _ => continue,
        };
        for url in urls {
            let Some((mime, data)) = url.strip_prefix("data:").and_then(|s| s.split_once(";base64,")) else {
                continue;
            };
            if !valid_mime(mime) || data.is_empty() {
                continue;
            }
            let Ok(bytes) = STANDARD.decode(data) else { continue };
            let hash = compute_content_hash(&bytes);
            let reference = format!("wb-asset:{hash};{mime}");
            assets.entry(hash).or_insert_with(|| (bytes, mime.to_owned()));
            *url = reference;
        }
    }
    assets.into_iter().map(|(hash, (bytes, mime))| (hash, bytes, mime)).collect()
}

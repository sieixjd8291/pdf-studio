use crate::whiteboard::{ElementKind, ElementStyle, NotebookWorkspace, WhiteboardElement, WhiteboardPage};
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

pub fn encode_page_chunk_v3(page: &WhiteboardPage) -> Vec<u8> {
    let mut envelope = page.clone();
    let mut styles: Vec<ElementStyle> = Vec::new();
    let mut freehands: Vec<WhiteboardElement> = Vec::new();
    envelope.elements.retain(|el| {
        if matches!(el.kind, ElementKind::Freehand { .. }) {
            freehands.push(el.clone());
            false
        } else {
            true
        }
    });

    let mut ink = Vec::new();
    put(freehands.len() as u64, &mut ink);
    let mut last_updated_at: i64 = 0;
    for el in &freehands {
        let style_idx = styles
            .iter()
            .position(|s| s == &el.style)
            .unwrap_or_else(|| {
                let idx = styles.len();
                styles.push(el.style.clone());
                idx
            });
        let (points, pressures) = match &el.kind {
            ElementKind::Freehand { points, pressures } => (points, pressures),
            _ => continue,
        };
        let has_pressures = !pressures.is_empty()
            && !pressures.iter().all(|&v| (v - 0.5).abs() < 1e-4);
        let has_angle = el.angle.abs() > 1e-6;
        let has_groups = !el.group_ids.is_empty();
        let flags: u8 = (u8::from(has_angle))
            | (u8::from(has_groups) << 1)
            | (u8::from(el.locked) << 2)
            | (u8::from(has_pressures) << 3);
        ink.push(flags);

        let id_bytes = el.id.as_bytes();
        put(id_bytes.len() as u64, &mut ink);
        ink.extend_from_slice(id_bytes);
        put(style_idx as u64, &mut ink);

        let mut zero = 0i64;
        delta((el.x * 16.0).round() as i64, &mut zero, &mut ink);
        zero = 0;
        delta((el.y * 16.0).round() as i64, &mut zero, &mut ink);
        zero = 0;
        delta((el.width * 16.0).round() as i64, &mut zero, &mut ink);
        zero = 0;
        delta((el.height * 16.0).round() as i64, &mut zero, &mut ink);
        if has_angle {
            ink.extend_from_slice(&el.angle.to_le_bytes());
        }
        put(u64::from(el.seed), &mut ink);
        zero = 0;
        delta(el.z_index, &mut zero, &mut ink);
        delta(el.updated_at as i64, &mut last_updated_at, &mut ink);
        if has_groups {
            put(el.group_ids.len() as u64, &mut ink);
            for gid in &el.group_ids {
                let gb = gid.as_bytes();
                put(gb.len() as u64, &mut ink);
                ink.extend_from_slice(gb);
            }
        }

        put(points.len() as u64, &mut ink);
        let (mut lx, mut ly) = (0i64, 0i64);
        for [px, py] in points {
            delta((px * 16.0).round() as i64, &mut lx, &mut ink);
            delta((py * 16.0).round() as i64, &mut ly, &mut ink);
        }
        if has_pressures {
            put(pressures.len() as u64, &mut ink);
            let mut lp = 0i64;
            for &pv in pressures {
                delta((pv.clamp(0.0, 1.0) * 1024.0).round() as i64, &mut lp, &mut ink);
            }
        }
    }

    let mut out = b"WBPG\x03".to_vec();
    let json = serde_json::to_vec(&envelope).expect("serializable page");
    put(json.len() as u64, &mut out);
    out.extend(json);
    let styles_json = serde_json::to_vec(&styles).expect("serializable styles");
    put(styles_json.len() as u64, &mut out);
    out.extend(styles_json);
    out.extend(ink);
    out
}

fn decode_page_chunk_v3(mut input: &[u8]) -> Result<WhiteboardPage, String> {
    let env_len = usize::try_from(get(&mut input)?).map_err(|_| "Invalid length")?;
    let (json, rest) = input.split_at_checked(env_len).ok_or("Truncated page")?;
    input = rest;
    let mut page: WhiteboardPage = serde_json::from_slice(json).map_err(|e| e.to_string())?;

    let styles_len = usize::try_from(get(&mut input)?).map_err(|_| "Invalid styles length")?;
    let (styles_json, rest) = input.split_at_checked(styles_len).ok_or("Truncated styles")?;
    let mut ink = rest;
    let styles: Vec<ElementStyle> =
        serde_json::from_slice(styles_json).map_err(|e| e.to_string())?;

    let count = usize::try_from(get(&mut ink)?).map_err(|_| "Invalid stroke count")?;
    if count > ink.len() {
        return Err("Invalid stroke count".into());
    }
    page.elements.reserve(count);
    let mut last_updated_at: i64 = 0;

    for _ in 0..count {
        let (&flags, rest) = ink.split_first().ok_or("Truncated stroke flags")?;
        ink = rest;
        let has_angle = (flags & 1) != 0;
        let has_groups = (flags & 2) != 0;
        let locked = (flags & 4) != 0;
        let has_pressures = (flags & 8) != 0;

        let id_len = usize::try_from(get(&mut ink)?).map_err(|_| "Invalid id length")?;
        let (id_bytes, rest) = ink.split_at_checked(id_len).ok_or("Truncated stroke id")?;
        ink = rest;
        let id = std::str::from_utf8(id_bytes)
            .map_err(|_| "Invalid UTF-8 stroke id")?
            .to_owned();

        let style_idx = usize::try_from(get(&mut ink)?).map_err(|_| "Invalid style index")?;
        let style = styles
            .get(style_idx)
            .ok_or("Style index out of range")?
            .clone();

        let mut zero = 0i64;
        let x = next(&mut ink, &mut zero)? as f64 / 16.0;
        zero = 0;
        let y = next(&mut ink, &mut zero)? as f64 / 16.0;
        zero = 0;
        let width = next(&mut ink, &mut zero)? as f64 / 16.0;
        zero = 0;
        let height = next(&mut ink, &mut zero)? as f64 / 16.0;
        let angle = if has_angle {
            let (ab, rest) = ink.split_at_checked(8).ok_or("Truncated angle")?;
            ink = rest;
            f64::from_le_bytes(ab.try_into().map_err(|_| "Invalid angle")?)
        } else {
            0.0
        };
        let seed = u32::try_from(get(&mut ink)?).map_err(|_| "Invalid seed")?;
        zero = 0;
        let z_index = next(&mut ink, &mut zero)?;
        let updated_at = u64::try_from(next(&mut ink, &mut last_updated_at)?)
            .map_err(|_| "Invalid updated_at")?;

        let mut group_ids = Vec::new();
        if has_groups {
            let glen = usize::try_from(get(&mut ink)?).map_err(|_| "Invalid group count")?;
            if glen > ink.len() {
                return Err("Invalid group count".into());
            }
            group_ids.reserve(glen);
            for _ in 0..glen {
                let gl = usize::try_from(get(&mut ink)?).map_err(|_| "Invalid group id len")?;
                let (gb, rest) = ink.split_at_checked(gl).ok_or("Truncated group id")?;
                ink = rest;
                group_ids.push(
                    std::str::from_utf8(gb)
                        .map_err(|_| "Invalid UTF-8 group id")?
                        .to_owned(),
                );
            }
        }

        let n = usize::try_from(get(&mut ink)?).map_err(|_| "Invalid points length")?;
        if n.saturating_mul(2) > ink.len() {
            return Err("Invalid points length".into());
        }
        let mut points = Vec::with_capacity(n);
        let (mut lx, mut ly) = (0i64, 0i64);
        for _ in 0..n {
            let px = next(&mut ink, &mut lx)? as f64 / 16.0;
            let py = next(&mut ink, &mut ly)? as f64 / 16.0;
            points.push([px, py]);
        }

        let mut pressures = Vec::new();
        if has_pressures {
            let m = usize::try_from(get(&mut ink)?).map_err(|_| "Invalid pressures length")?;
            if m > ink.len() {
                return Err("Invalid pressures length".into());
            }
            pressures.reserve(m);
            let mut lp = 0i64;
            for _ in 0..m {
                let v = next(&mut ink, &mut lp)?;
                if !(0..=1024).contains(&v) {
                    return Err("Invalid pressure".into());
                }
                pressures.push(v as f64 / 1024.0);
            }
        }

        page.elements.push(WhiteboardElement {
            id,
            x,
            y,
            width,
            height,
            angle,
            seed,
            style,
            kind: ElementKind::Freehand { points, pressures },
            group_ids,
            locked,
            z_index,
            updated_at,
        });
    }

    if !ink.is_empty() {
        return Err("Extra page bytes".into());
    }
    Ok(page)
}

pub fn decode_page_chunk(bytes: &[u8]) -> Result<WhiteboardPage, String> {
    if let Some(rest) = bytes.strip_prefix(b"WBPG\x03") {
        return decode_page_chunk_v3(rest);
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::whiteboard::{ElementStyle, WhiteboardElement};

    fn sample_element(id: &str, kind: ElementKind) -> WhiteboardElement {
        WhiteboardElement {
            id: id.into(),
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
            angle: 0.0,
            seed: 42,
            style: ElementStyle::default(),
            kind,
            group_ids: Vec::new(),
            locked: false,
            z_index: 1,
            updated_at: 1000,
        }
    }

    #[test]
    fn wbpg_v2_round_trip_preserves_strokes_and_rejects_corrupt_frames() {
        let mut page = WhiteboardPage::new("p1".into(), "Page 1".into(), 1000);
        let pts = vec![[0.0, 0.0], [12.34, -4.56], [100.05, 88.91], [-23.44, 15.0]];
        let prs = vec![0.1, 0.5, 0.85, 1.0];
        page.elements.push(sample_element(
            "e1",
            ElementKind::Freehand { points: pts.clone(), pressures: prs.clone() },
        ));
        page.elements.push(sample_element(
            "e2",
            ElementKind::Image {
                data_url: String::new(),
                natural_width: 64,
                natural_height: 64,
                crop: None,
                asset_id: Some(compute_content_hash(b"img")),
            },
        ));

        let encoded = encode_page_chunk(&page);
        assert!(encoded.starts_with(b"WBPG\x02"));
        let gz = gzip(&encoded).expect("gzip");
        let decoded = decode_page_chunk(&inflate(&gz).expect("inflate")).expect("decode");
        assert_eq!(decoded.id, page.id);
        assert_eq!(decoded.elements.len(), 2);
        match &decoded.elements[0].kind {
            ElementKind::Freehand { points, pressures } => {
                assert_eq!(points.len(), pts.len());
                assert_eq!(pressures.len(), prs.len());
                for (a, b) in points.iter().zip(&pts) {
                    assert!((a[0] - b[0]).abs() <= 0.051);
                    assert!((a[1] - b[1]).abs() <= 0.051);
                }
                for (a, b) in pressures.iter().zip(&prs) {
                    assert!((a - b).abs() <= 1.0 / 1024.0 + 1e-6);
                }
            }
            _ => panic!("expected freehand"),
        }
        assert_eq!(decoded.elements[1], page.elements[1]);
        assert!(decode_page_chunk(b"BAD!").is_err());
        assert!(decode_page_chunk(&encoded[..encoded.len() - 1]).is_err());
    }

    #[test]
    fn wbpg_v3_round_trip_deduplicates_styles_and_packs_strokes() {
        let mut page = WhiteboardPage::new("p3".into(), "Page 3".into(), 3000);
        let pts = vec![[0.0, 0.0], [12.375, -4.5], [100.0625, 88.875]];
        let prs = vec![0.15, 0.65, 0.95];
        for i in 0..10 {
            page.elements.push(sample_element(
                &format!("s{i}"),
                ElementKind::Freehand {
                    points: pts.clone(),
                    pressures: if i % 2 == 0 { prs.clone() } else { vec![0.5; 3] },
                },
            ));
        }
        let encoded_v3 = encode_page_chunk_v3(&page);
        let encoded_v2 = encode_page_chunk(&page);
        assert!(encoded_v3.starts_with(b"WBPG\x03"));
        assert!(encoded_v3.len() < encoded_v2.len());
        let decoded = decode_page_chunk(&encoded_v3).expect("decode v3");
        assert_eq!(decoded.elements.len(), 10);
        match &decoded.elements[0].kind {
            ElementKind::Freehand { points, pressures } => {
                assert_eq!(points.len(), pts.len());
                assert_eq!(pressures.len(), prs.len());
                for (a, b) in points.iter().zip(&pts) {
                    assert!((a[0] - b[0]).abs() <= 1.0 / 16.0 + 1e-6);
                    assert!((a[1] - b[1]).abs() <= 1.0 / 16.0 + 1e-6);
                }
            }
            _ => panic!("expected freehand"),
        }
        assert!(decode_page_chunk(&encoded_v3[..encoded_v3.len() - 1]).is_err());
    }

    #[test]
    fn extract_inline_assets_deduplicates_identical_media() {
        let mut page = WhiteboardPage::new("p2".into(), "Page 2".into(), 2000);
        let raw = b"identical-png-bytes";
        let data_url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(raw)
        );
        let expected_hash = compute_content_hash(raw);
        assert!(is_hash(&expected_hash));
        for id in ["i1", "i2"] {
            page.elements.push(sample_element(
                id,
                ElementKind::Image {
                    data_url: data_url.clone(),
                    natural_width: 10,
                    natural_height: 10,
                    crop: None,
                    asset_id: None,
                },
            ));
        }
        let extracted = extract_inline_assets(&mut page);
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].0, expected_hash);
        assert_eq!(extracted[0].1, raw);
        assert_eq!(extracted[0].2, "image/png");
        for el in &page.elements {
            if let ElementKind::Image { data_url, asset_id, .. } = &el.kind {
                assert!(data_url.is_empty());
                assert_eq!(asset_id.as_deref(), Some(expected_hash.as_str()));
            }
        }
    }
}

/// Pure-Rust IEEE 802.3 CRC-32 and PKZIP (`STORE` method 0 + lossless `DEFLATE` method 8)
/// archive generator with zero C dependencies and tiny WASM footprint.
use flate2::read::{DeflateDecoder, GzDecoder};
use flate2::write::{DeflateEncoder, GzEncoder};
use flate2::Compression;
use std::io::{Read, Write};

const fn build_crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut j = 0;
        while j < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            j += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC32_TABLE: [u32; 256] = build_crc32_table();

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        let idx = ((crc ^ (b as u32)) & 0xFF) as usize;
        crc = (crc >> 8) ^ CRC32_TABLE[idx];
    }
    !crc
}

pub fn inflate_raw_deflate(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = DeflateDecoder::new(data);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("Failed to decompress DEFLATE entry: {e}"))?;
    Ok(out)
}

pub fn gzip_compress(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(data)
        .map_err(|e| format!("Failed to gzip-compress payload: {e}"))?;
    encoder
        .finish()
        .map_err(|e| format!("Failed to finalize gzip payload: {e}"))
}

pub fn gzip_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(data);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("Failed to decompress gzip payload: {e}"))?;
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct ZipEntry {
    pub path: String,
    pub data: Vec<u8>,
}

pub struct ZipBuilder {
    entries: Vec<(ZipEntry, bool)>,
}

impl Default for ZipBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl ZipBuilder {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn add_file(&mut self, path: impl Into<String>, data: Vec<u8>) {
        let clean = path.into().trim_start_matches('/').replace('\\', "/");
        self.entries.push((ZipEntry { path: clean, data }, false));
    }

    /// Add a file using lossless RFC 1951 `DEFLATE` (method 8), automatically falling back to
    /// `STORE` (method 0) if the compressed payload is not strictly smaller than the original.
    pub fn add_file_deflated(&mut self, path: impl Into<String>, data: Vec<u8>) {
        let clean = path.into().trim_start_matches('/').replace('\\', "/");
        self.entries.push((ZipEntry { path: clean, data }, true));
    }

    pub fn finish(&self) -> Vec<u8> {
        let estimated_bytes: usize = self
            .entries
            .iter()
            .map(|(e, _)| e.data.len() + e.path.len() * 2 + 80)
            .sum::<usize>()
            + 32;
        let mut writer = StoredZipWriter::with_capacity(estimated_bytes, self.entries.len());
        for (entry, deflate) in &self.entries {
            if *deflate {
                writer.write_entry_deflated(&entry.path, &entry.data);
            } else {
                writer.write_entry(&entry.path, &entry.data);
            }
        }
        writer.finish()
    }

    pub fn into_bytes(self) -> Vec<u8> {
        let estimated_bytes: usize = self
            .entries
            .iter()
            .map(|(e, _)| e.data.len() + e.path.len() * 2 + 80)
            .sum::<usize>()
            + 32;
        let mut writer = StoredZipWriter::with_capacity(estimated_bytes, self.entries.len());
        for (entry, deflate) in self.entries {
            if deflate {
                writer.write_entry_deflated(&entry.path, &entry.data);
            } else {
                writer.write_entry(&entry.path, &entry.data);
            }
        }
        writer.finish()
    }
}

/// Writes stored or deflated entries directly into the output without retaining source buffers.
#[derive(Default)]
pub struct StoredZipWriter {
    out: Vec<u8>,
    central_dir: Vec<u8>,
    count: usize,
}

impl StoredZipWriter {
    pub fn with_capacity(estimated_payload_bytes: usize, estimated_entries: usize) -> Self {
        Self {
            out: Vec::with_capacity(estimated_payload_bytes.saturating_add(estimated_entries * 64 + 64)),
            central_dir: Vec::with_capacity(estimated_entries * 80),
            count: 0,
        }
    }

    pub fn add_file(&mut self, path: &str, data: &[u8]) {
        if path.starts_with('/') || path.contains('\\') {
            self.write_entry(&path.trim_start_matches('/').replace('\\', "/"), data);
        } else {
            self.write_entry(path, data);
        }
    }

    pub fn add_file_deflated(&mut self, path: &str, data: &[u8]) {
        if path.starts_with('/') || path.contains('\\') {
            self.write_entry_deflated(&path.trim_start_matches('/').replace('\\', "/"), data);
        } else {
            self.write_entry_deflated(path, data);
        }
    }

    pub fn add_file_deflated_fast(&mut self, path: &str, data: &[u8]) {
        if path.starts_with('/') || path.contains('\\') {
            self.write_entry_deflated_level(
                &path.trim_start_matches('/').replace('\\', "/"),
                data,
                Compression::fast(),
            );
        } else {
            self.write_entry_deflated_level(path, data, Compression::fast());
        }
    }

    fn write_entry(&mut self, name: &str, data: &[u8]) {
        self.write_entry_with_method(name, 0, data, data.len() as u32, crc32_ieee(data));
    }

    fn write_entry_deflated(&mut self, name: &str, data: &[u8]) {
        self.write_entry_deflated_level(name, data, Compression::default());
    }

    fn write_entry_deflated_level(&mut self, name: &str, data: &[u8], level: Compression) {
        let crc = crc32_ieee(data);
        let uncomp_size = data.len() as u32;
        if data.len() >= 64 {
            let mut encoder = DeflateEncoder::new(Vec::new(), level);
            if encoder.write_all(data).is_ok() {
                if let Ok(compressed) = encoder.finish() {
                    if compressed.len() < data.len() {
                        self.write_entry_with_method(name, 8, &compressed, uncomp_size, crc);
                        return;
                    }
                }
            }
        }
        self.write_entry_with_method(name, 0, data, uncomp_size, crc);
    }

    fn write_entry_with_method(
        &mut self,
        name: &str,
        method: u16,
        payload: &[u8],
        uncomp_size: u32,
        crc: u32,
    ) {
        let out = &mut self.out;
        let central_dir = &mut self.central_dir;
        let name_bytes = name.as_bytes();
        let comp_size = payload.len() as u32;
        let local_offset = out.len() as u32;

        // Local file header (0x04034b50)
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed (2.0)
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x5821u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(payload);

        // Central directory header (0x02014b50)
        central_dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        central_dir.extend_from_slice(&method.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0x5821u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&comp_size.to_le_bytes());
        central_dir.extend_from_slice(&uncomp_size.to_le_bytes());
        central_dir.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // disk number
        central_dir.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&local_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
        self.count += 1;
    }

    pub fn finish(self) -> Vec<u8> {
        let Self { mut out, central_dir, count } = self;
        let cd_offset = out.len() as u32;
        let cd_size = central_dir.len() as u32;
        let count = count as u16;
        out.extend_from_slice(&central_dir);

        // End of central directory record (0x06054b50)
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // disk num
        out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_zip_keeps_stored_headers_and_entry_order() {
        let mut writer = StoredZipWriter::default();
        writer.add_file("/scan\\page1.jpg", b"123456789");
        writer.add_file("scan/page2.jpg", b"second");
        let archive = writer.finish();
        let name = b"scan/page1.jpg";
        let second_name = b"scan/page2.jpg";
        let second_data = b"second";
        let second_offset = 30 + name.len() + 9;
        let central_offset = second_offset + 30 + second_name.len() + second_data.len();
        let eocd_offset = archive.len() - 22;
        let eocd = &archive[eocd_offset..];

        assert_eq!(&archive[..4], b"PK\x03\x04");
        assert_eq!(&archive[8..10], &[0, 0]);
        assert_eq!(&archive[14..18], &0xcbf4_3926u32.to_le_bytes());
        assert_eq!(&archive[30..30 + name.len()], name);
        assert_eq!(&archive[30 + name.len()..second_offset], b"123456789");
        assert_eq!(&archive[second_offset..second_offset + 4], b"PK\x03\x04");
        let second_name_end = second_offset + 30 + second_name.len();
        assert_eq!(&archive[second_offset + 30..second_name_end], second_name);
        assert_eq!(&archive[second_name_end..central_offset], second_data);
        assert_eq!(&eocd[..4], b"PK\x05\x06");
        assert_eq!(&eocd[10..12], &[2, 0]);
        assert_eq!(&eocd[16..20], &(central_offset as u32).to_le_bytes());
        assert_eq!(&eocd[12..16], &((eocd_offset - central_offset) as u32).to_le_bytes());

        let central_second = central_offset + 46 + name.len();
        for (offset, file_offset, file_name) in [
            (central_offset, 0, name),
            (central_second, second_offset, second_name),
        ] {
            assert_eq!(&archive[offset..offset + 4], b"PK\x01\x02");
            assert_eq!(&archive[offset + 42..offset + 46], &(file_offset as u32).to_le_bytes());
            assert_eq!(&archive[offset + 46..offset + 46 + file_name.len()], file_name);
        }

        let mut legacy = ZipBuilder::new();
        legacy.add_file("/scan\\page1.jpg", b"123456789".to_vec());
        legacy.add_file("scan/page2.jpg", b"second".to_vec());
        assert_eq!(archive, legacy.finish());
    }

    #[test]
    fn deflated_zip_entry_round_trips_and_shrinks_json() {
        let payload = br#"{"pages":[{"id":"p1","elements":[{"kind":"Freehand","points":[[0,0],[1,1],[2,2],[3,3],[4,4],[5,5],[6,6],[7,7]]}]}]}"#.repeat(8);
        let mut builder = ZipBuilder::new();
        builder.add_file_deflated("workspace.json", payload.clone());
        builder.add_file_deflated("tiny.txt", b"short".to_vec());
        let archive = builder.into_bytes();

        // First entry must use DEFLATE (method 8) and be strictly smaller than original
        assert_eq!(&archive[..4], b"PK\x03\x04");
        assert_eq!(&archive[8..10], &8u16.to_le_bytes());
        assert_eq!(&archive[14..18], &crc32_ieee(&payload).to_le_bytes());
        let comp_len = u32::from_le_bytes(archive[18..22].try_into().unwrap()) as usize;
        let uncomp_len = u32::from_le_bytes(archive[22..26].try_into().unwrap()) as usize;
        assert_eq!(uncomp_len, payload.len());
        assert!(comp_len < uncomp_len);
        let name_len = u16::from_le_bytes(archive[26..28].try_into().unwrap()) as usize;
        let inflated = inflate_raw_deflate(&archive[30 + name_len..30 + name_len + comp_len]).unwrap();
        assert_eq!(inflated, payload);

        // Second entry ("short") falls back to STORE (method 0)
        let second_off = 30 + name_len + comp_len;
        assert_eq!(&archive[second_off..second_off + 4], b"PK\x03\x04");
        assert_eq!(&archive[second_off + 8..second_off + 10], &0u16.to_le_bytes());

        // Gzip helper round-trip
        let gz = gzip_compress(&payload).unwrap();
        assert!(gz.len() < payload.len());
        assert_eq!(gzip_decompress(&gz).unwrap(), payload);
    }
}

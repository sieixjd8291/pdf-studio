use image::codecs::jpeg::JpegEncoder;
use image::ColorType;
use serde::{Deserialize, Serialize};
use std::borrow::Borrow;
use std::io::Write;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfBookmark {
    pub title: String,
    /// Zero-based target page index
    pub page_index: usize,
}

#[derive(Debug, Clone)]
pub struct PdfImagePage<Jpeg = Vec<u8>> {
    pub width_pt: f32,
    pub height_pt: f32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub jpeg_bytes: Jpeg,
    /// Optional `[x_pt, y_pt, w_pt, h_pt]` placement box inside `(0, 0, width_pt, height_pt)`.
    /// When `None`, the image fills the full page box.
    pub draw_rect: Option<[f32; 4]>,
}

impl PdfImagePage {
    pub fn from_rgba(
        rgba: &[u8],
        pixel_width: u32,
        pixel_height: u32,
        width_pt: f32,
        height_pt: f32,
        jpeg_quality: u8,
    ) -> Result<Self, String> {
        let expected_len = (pixel_width as usize)
            .checked_mul(pixel_height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| "Invalid RGBA buffer dimensions".to_string())?;
        if rgba.len() != expected_len {
            return Err("Invalid RGBA buffer dimensions".to_string());
        }
        // Convert RGBA -> RGB8 on white paper background so DCTDecode is 100% universal.
        // Fast-path opaque pixels (the common scan case) to avoid float blending per pixel.
        let mut rgb = Vec::with_capacity((pixel_width as usize) * (pixel_height as usize) * 3);
        for px in rgba.chunks_exact(4) {
            if px[3] == 255 {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            } else {
                let a = (px[3] as u16) as f32 / 255.0;
                let inv = 255.0 * (1.0 - a);
                rgb.push(((px[0] as f32) * a + inv).round().clamp(0.0, 255.0) as u8);
                rgb.push(((px[1] as f32) * a + inv).round().clamp(0.0, 255.0) as u8);
                rgb.push(((px[2] as f32) * a + inv).round().clamp(0.0, 255.0) as u8);
            }
        }

        let est_jpeg = ((pixel_width as usize) * (pixel_height as usize) / 6).max(4096);
        let mut jpeg_bytes = Vec::with_capacity(est_jpeg);
        let mut enc = JpegEncoder::new_with_quality(&mut jpeg_bytes, jpeg_quality.clamp(10, 100));
        enc.encode(&rgb, pixel_width, pixel_height, ColorType::Rgb8.into())
            .map_err(|e| format!("JPEG encode error: {e}"))?;

        Ok(Self {
            width_pt,
            height_pt,
            pixel_width,
            pixel_height,
            jpeg_bytes,
            draw_rect: None,
        })
    }

    /// Encodes `rgba` at `jpeg_quality` and centers it aspect-ratio-fitted inside
    /// `(margin_pt, margin_pt, width_pt - 2*margin_pt, height_pt - 2*margin_pt)`.
    pub fn from_rgba_fitted(
        rgba: &[u8],
        pixel_width: u32,
        pixel_height: u32,
        width_pt: f32,
        height_pt: f32,
        margin_pt: f32,
        jpeg_quality: u8,
    ) -> Result<Self, String> {
        Ok(Self::from_rgba(
            rgba,
            pixel_width,
            pixel_height,
            width_pt,
            height_pt,
            jpeg_quality,
        )?
        .with_fitted_placement(margin_pt))
    }
}

impl<Jpeg> PdfImagePage<Jpeg> {
    /// Fits the embedded image in page points without changing its pixel dimensions or JPEG bytes.
    pub fn with_fitted_placement(mut self, margin_pt: f32) -> Self {
        self.fit_placement(margin_pt);
        self
    }

    pub fn fit_placement(&mut self, margin_pt: f32) {
        let avail_w = (self.width_pt - margin_pt * 2.0).max(1.0);
        let avail_h = (self.height_pt - margin_pt * 2.0).max(1.0);
        let pw = self.pixel_width.max(1) as f32;
        let ph = self.pixel_height.max(1) as f32;
        let fit = (avail_w / pw).min(avail_h / ph);
        let dw = (pw * fit).max(1.0);
        let dh = (ph * fit).max(1.0);
        let dx = (self.width_pt - dw) * 0.5;
        let dy = (self.height_pt - dh) * 0.5;
        self.draw_rect = Some([dx, dy, dw, dh]);
    }
}

fn escape_pdf_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\r' | '\n' => out.push(' '),
            c if c.is_ascii() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// Reads `(width, height)` from a JPEG byte stream header (SOF0..SOF15) without decoding pixels.
pub fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 3 < data.len() {
        while i < data.len() && data[i] != 0xFF {
            i += 1;
        }
        while i < data.len() && data[i] == 0xFF {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
        let marker = data[i];
        i += 1;
        // Standalone markers without length
        if marker == 0xD8 || marker == 0xD9 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if i + 2 > data.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > data.len() {
            break;
        }
        // SOF markers (excluding DHT 0xC4, JPG 0xC8, DAC 0xCC)
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof && seg_len >= 7 {
            let h = u16::from_be_bytes([data[i + 3], data[i + 4]]) as u32;
            let w = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        i += seg_len;
    }
    None
}

/// Streams JPEG pages directly into a `%PDF-1.4` output buffer one page at a time so
/// callers can release each page's RGBA/JPEG buffer immediately after pushing it.
pub struct IncrementalPdfWriter {
    out: Vec<u8>,
    page_offsets: Vec<[usize; 3]>,
}

impl IncrementalPdfWriter {
    pub fn with_capacity(expected_pages: usize, estimated_bytes: usize) -> Self {
        let mut out = Vec::with_capacity(estimated_bytes.saturating_add(expected_pages * 512 + 2048));
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
        Self {
            out,
            page_offsets: Vec::with_capacity(expected_pages),
        }
    }

    pub fn page_count(&self) -> usize {
        self.page_offsets.len()
    }

    pub fn push_page<Jpeg: AsRef<[u8]>>(&mut self, page: &PdfImagePage<Jpeg>) {
        let i = self.page_offsets.len();
        let jpeg = page.jpeg_bytes.as_ref();
        let page_id = 3 + i * 3;
        let content_id = 4 + i * 3;
        let img_id = 5 + i * 3;

        let [dx, dy, dw, dh] = page
            .draw_rect
            .unwrap_or([0.0, 0.0, page.width_pt, page.height_pt]);
        let content_stream = format!(
            "q\n{:.3} 0 0 {:.3} {:.3} {:.3} cm\n/Im0 Do\nQ\n",
            dw, dh, dx, dy
        );

        let page_off = self.out.len();
        let _ = writeln!(
            self.out,
            "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /XObject << /Im0 {img_id} 0 R >> >> /Contents {content_id} 0 R >>\nendobj",
            page.width_pt, page.height_pt
        );

        let content_off = self.out.len();
        let _ = write!(
            self.out,
            "{content_id} 0 obj\n<< /Length {} >>\nstream\n",
            content_stream.len()
        );
        self.out.extend_from_slice(content_stream.as_bytes());
        self.out.extend_from_slice(b"endstream\nendobj\n");

        let img_off = self.out.len();
        let _ = write!(
            self.out,
            "{img_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            page.pixel_width,
            page.pixel_height,
            jpeg.len()
        );
        self.out.extend_from_slice(jpeg);
        self.out.extend_from_slice(b"\nendstream\nendobj\n");

        self.page_offsets.push([page_off, content_off, img_off]);
    }

    pub fn finish(mut self, bookmarks: &[PdfBookmark]) -> Vec<u8> {
        let n_pages = self.page_offsets.len();
        let valid_bookmarks: Vec<&PdfBookmark> = bookmarks
            .iter()
            .filter(|b| b.page_index < n_pages && !b.title.trim().is_empty())
            .collect();
        let has_outlines = !valid_bookmarks.is_empty();
        let outlines_root_id = 3 + n_pages * 3;
        let total_objects =
            2 + n_pages * 3 + if has_outlines { 1 + valid_bookmarks.len() } else { 0 };

        let mut offsets = vec![0usize; total_objects + 1];
        for (i, &[p, c, img]) in self.page_offsets.iter().enumerate() {
            offsets[3 + i * 3] = p;
            offsets[4 + i * 3] = c;
            offsets[5 + i * 3] = img;
        }

        offsets[1] = self.out.len();
        if has_outlines {
            let _ = writeln!(
                self.out,
                "1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Outlines {outlines_root_id} 0 R /PageMode /UseOutlines >>\nendobj"
            );
        } else {
            let _ = writeln!(self.out, "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj");
        }

        offsets[2] = self.out.len();
        let _ = write!(self.out, "2 0 obj\n<< /Type /Pages /Kids [");
        for i in 0..n_pages {
            if i > 0 {
                self.out.push(b' ');
            }
            let _ = write!(self.out, "{} 0 R", 3 + i * 3);
        }
        let _ = writeln!(self.out, "] /Count {n_pages} >>\nendobj");

        if has_outlines {
            let first_item_id = outlines_root_id + 1;
            let last_item_id = outlines_root_id + valid_bookmarks.len();
            offsets[outlines_root_id] = self.out.len();
            let _ = writeln!(
                self.out,
                "{outlines_root_id} 0 obj\n<< /Type /Outlines /First {first_item_id} 0 R /Last {last_item_id} 0 R /Count {} >>\nendobj",
                valid_bookmarks.len()
            );

            for (idx, bm) in valid_bookmarks.iter().enumerate() {
                let item_id = first_item_id + idx;
                let target_page_id = 3 + bm.page_index * 3;
                let prev_part = if idx > 0 {
                    format!(" /Prev {} 0 R", item_id - 1)
                } else {
                    String::new()
                };
                let next_part = if idx + 1 < valid_bookmarks.len() {
                    format!(" /Next {} 0 R", item_id + 1)
                } else {
                    String::new()
                };
                offsets[item_id] = self.out.len();
                let _ = writeln!(
                    self.out,
                    "{item_id} 0 obj\n<< /Title ({}) /Parent {outlines_root_id} 0 R{prev_part}{next_part} /Dest [{target_page_id} 0 R /Fit] >>\nendobj",
                    escape_pdf_string(&bm.title)
                );
            }
        }

        let xref_offset = self.out.len();
        let _ = writeln!(self.out, "xref\n0 {}", total_objects + 1);
        let _ = writeln!(self.out, "0000000000 65535 f ");
        for offset in offsets.iter().skip(1) {
            let _ = writeln!(self.out, "{offset:010} 00000 n ");
        }
        let _ = writeln!(
            self.out,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
            total_objects + 1,
            xref_offset
        );

        self.out
    }
}

/// Generates a standards-compliant `%PDF-1.4` binary document containing embedded JPEG
/// full-bleed or custom-point pages plus optional Chapter Outlines (Bookmarks).
pub fn build_pdf_from_pages(pages: &[PdfImagePage], bookmarks: &[PdfBookmark]) -> Vec<u8> {
    write_pdf::<Vec<u8>, _>(pages.iter(), pdf_capacity(pages), bookmarks)
}

/// Consumes the page list, releasing each owned JPEG after it is embedded.
pub fn build_pdf_from_owned_pages<Jpeg: AsRef<[u8]>>(
    pages: Vec<PdfImagePage<Jpeg>>,
    bookmarks: &[PdfBookmark],
) -> Vec<u8> {
    let capacity = pdf_capacity(&pages);
    write_pdf::<Jpeg, _>(pages.into_iter(), capacity, bookmarks)
}

fn pdf_capacity<Jpeg: AsRef<[u8]>>(pages: &[PdfImagePage<Jpeg>]) -> usize {
    pages
        .iter()
        .map(|page| page.jpeg_bytes.as_ref().len() + 512)
        .sum::<usize>()
        + 2048
}

fn write_pdf<Jpeg: AsRef<[u8]>, Page: Borrow<PdfImagePage<Jpeg>>>(
    pages: impl ExactSizeIterator<Item = Page>,
    capacity: usize,
    bookmarks: &[PdfBookmark],
) -> Vec<u8> {
    // Object ID allocation:
    // 1: Catalog
    // 2: Pages root
    // For each page i in 0..N:
    //   page_obj = 3 + i * 3
    //   content_obj = 4 + i * 3
    //   image_obj = 5 + i * 3
    // Optional Outlines root + items follow after pages.
    let n_pages = pages.len();
    let valid_bookmarks: Vec<&PdfBookmark> = bookmarks
        .iter()
        .filter(|b| b.page_index < n_pages && !b.title.trim().is_empty())
        .collect();
    let has_outlines = !valid_bookmarks.is_empty();
    let outlines_root_id = 3 + n_pages * 3;
    let total_objects = 2 + n_pages * 3 + if has_outlines { 1 + valid_bookmarks.len() } else { 0 };

    let mut out: Vec<u8> = Vec::with_capacity(capacity);
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets = vec![0usize; total_objects + 1];

    // Obj 1: Catalog
    offsets[1] = out.len();
    if has_outlines {
        let _ = writeln!(
            out,
            "1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Outlines {outlines_root_id} 0 R /PageMode /UseOutlines >>\nendobj"
        );
    } else {
        let _ = writeln!(out, "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj");
    }

    // Obj 2: Pages
    offsets[2] = out.len();
    let kids: Vec<String> = (0..n_pages)
        .map(|i| format!("{} 0 R", 3 + i * 3))
        .collect();
    let _ = writeln!(
        out,
        "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj",
        kids.join(" "),
        n_pages
    );

    // Per-page objects
    for (i, source_page) in pages.enumerate() {
        let page: &PdfImagePage<Jpeg> = source_page.borrow();
        let jpeg = page.jpeg_bytes.as_ref();
        let page_id = 3 + i * 3;
        let content_id = 4 + i * 3;
        let img_id = 5 + i * 3;

        let [dx, dy, dw, dh] = page
            .draw_rect
            .unwrap_or([0.0, 0.0, page.width_pt, page.height_pt]);
        let content_stream = format!(
            "q\n{:.3} 0 0 {:.3} {:.3} {:.3} cm\n/Im0 Do\nQ\n",
            dw, dh, dx, dy
        );

        offsets[page_id] = out.len();
        let _ = writeln!(
            out,
            "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /XObject << /Im0 {img_id} 0 R >> >> /Contents {content_id} 0 R >>\nendobj",
            page.width_pt, page.height_pt
        );

        offsets[content_id] = out.len();
        let _ = write!(
            out,
            "{content_id} 0 obj\n<< /Length {} >>\nstream\n",
            content_stream.len()
        );
        out.extend_from_slice(content_stream.as_bytes());
        out.extend_from_slice(b"endstream\nendobj\n");

        offsets[img_id] = out.len();
        let _ = write!(
            out,
            "{img_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            page.pixel_width,
            page.pixel_height,
            jpeg.len()
        );
        out.extend_from_slice(jpeg);
        out.extend_from_slice(b"\nendstream\nendobj\n");
    }

    // Optional Outlines (Book Chapter Splitter TOC bookmarks)
    if has_outlines {
        let first_item_id = outlines_root_id + 1;
        let last_item_id = outlines_root_id + valid_bookmarks.len();
        offsets[outlines_root_id] = out.len();
        let _ = writeln!(
            out,
            "{outlines_root_id} 0 obj\n<< /Type /Outlines /First {first_item_id} 0 R /Last {last_item_id} 0 R /Count {} >>\nendobj",
            valid_bookmarks.len()
        );

        for (idx, bm) in valid_bookmarks.iter().enumerate() {
            let item_id = first_item_id + idx;
            let target_page_id = 3 + bm.page_index * 3;
            let prev_part = if idx > 0 {
                format!(" /Prev {} 0 R", item_id - 1)
            } else {
                String::new()
            };
            let next_part = if idx + 1 < valid_bookmarks.len() {
                format!(" /Next {} 0 R", item_id + 1)
            } else {
                String::new()
            };
            offsets[item_id] = out.len();
            let _ = writeln!(
                out,
                "{item_id} 0 obj\n<< /Title ({}) /Parent {outlines_root_id} 0 R{prev_part}{next_part} /Dest [{target_page_id} 0 R /Fit] >>\nendobj",
                escape_pdf_string(&bm.title)
            );
        }
    }

    let xref_offset = out.len();
    let _ = writeln!(out, "xref\n0 {}", total_objects + 1);
    let _ = writeln!(out, "0000000000 65535 f ");
    for offset in offsets.iter().skip(1) {
        let _ = writeln!(out, "{offset:010} 00000 n ");
    }
    let _ = writeln!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF",
        total_objects + 1,
        xref_offset
    );

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::borrow::Cow;

    #[test]
    fn mixed_jpeg_payloads_match_legacy_pdf_bytes() {
        fn page<Jpeg>(jpeg_bytes: Jpeg, pixel_width: u32, pixel_height: u32) -> PdfImagePage<Jpeg> {
            PdfImagePage {
                width_pt: 612.0,
                height_pt: 792.0,
                pixel_width,
                pixel_height,
                jpeg_bytes,
                draw_rect: None,
            }
            .with_fitted_placement(18.0)
        }

        let first = [0xff, 0xd8, 1, 0xff, 0xd9];
        let second = [0xff, 0xd8, 2, 3, 0xff, 0xd9];
        let bookmarks = [PdfBookmark { title: "Page (2)".into(), page_index: 1 }];
        let legacy = build_pdf_from_pages(
            &[page(first.to_vec(), 1200, 800), page(second.to_vec(), 800, 1200)],
            &bookmarks,
        );
        let mixed = build_pdf_from_owned_pages(
            vec![
                page(Cow::Borrowed(first.as_slice()), 1200, 800),
                page(Cow::Owned(second.to_vec()), 800, 1200),
            ],
            &bookmarks,
        );
        assert_eq!(legacy, mixed);
        let first_pos = mixed.windows(first.len()).position(|bytes| bytes == first.as_slice()).unwrap();
        let second_pos = mixed.windows(second.len()).position(|bytes| bytes == second.as_slice()).unwrap();
        assert!(first_pos < second_pos);

        let pdf = String::from_utf8_lossy(&mixed);
        assert_eq!(pdf.matches("/MediaBox [0 0 612.000 792.000]").count(), 2);
        assert!(pdf.contains("576.000 0 0 384.000 18.000 204.000 cm"));
        assert!(pdf.contains("504.000 0 0 756.000 54.000 18.000 cm"));
        assert!(pdf.contains(r"/Title (Page \(2\))"));
        assert!(pdf.contains("/Dest [6 0 R /Fit]"));

        let (_, trailer) = pdf.rsplit_once("\nstartxref\n").unwrap();
        let xref_offset: usize = trailer.lines().next().unwrap().parse().unwrap();
        assert!(mixed[xref_offset..].starts_with(b"xref\n0 11\n"));
    }
}

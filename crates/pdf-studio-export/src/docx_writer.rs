use crate::zip_writer::StoredZipWriter;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocxBlock {
    pub heading: Option<String>,
    pub paragraphs: Vec<String>,
    pub page_break_after: bool,
}

#[derive(Debug, Clone)]
pub struct DocxImageBlock {
    pub heading: Option<String>,
    pub caption: Option<String>,
    pub jpeg_bytes: Vec<u8>,
    pub width_px: u32,
    pub height_px: u32,
    pub page_break_after: bool,
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// Builds a valid Microsoft Word `.docx` (ECMA-376 OpenXML) file in 100% pure Rust.
pub fn build_docx_bytes(title: &str, blocks: &[DocxBlock]) -> Vec<u8> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

    let mut body = String::with_capacity(blocks.len().saturating_mul(256).max(4096));
    if !title.trim().is_empty() {
        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:spacing w:after="240"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="36"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            escape_xml(title.trim())
        );
    }

    for block in blocks {
        if let Some(h) = &block.heading {
            if !h.trim().is_empty() {
                let _ = write!(
                    body,
                    r#"<w:p><w:pPr><w:spacing w:before="200" w:after="120"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="28"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                    escape_xml(h.trim())
                );
            }
        }
        for para in &block.paragraphs {
            for line in para.split('\n') {
                let _ = write!(
                    body,
                    r#"<w:p><w:pPr><w:spacing w:after="120"/></w:pPr><w:r><w:rPr><w:sz w:val="22"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                    escape_xml(line)
                );
            }
        }
        if block.page_break_after {
            body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
        }
    }

    let document_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    {body}
    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134"/>
    </w:sectPr>
  </w:body>
</w:document>"#
    );

    let est = content_types.len() + root_rels.len() + document_xml.len() + 512;
    let mut zip = StoredZipWriter::with_capacity(est, 3);
    zip.add_file("[Content_Types].xml", content_types.as_bytes());
    zip.add_file("_rels/.rels", root_rels.as_bytes());
    zip.add_file("word/document.xml", document_xml.as_bytes());
    zip.finish()
}

/// Builds a valid Microsoft Word `.docx` (ECMA-376 OpenXML) file embedding JPEG page/question images
/// without cloning the source JPEG buffers.
pub fn build_docx_with_images_bytes(title: &str, blocks: &[DocxImageBlock]) -> Vec<u8> {
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="jpg" ContentType="image/jpeg"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

    let mut doc_rels = String::with_capacity(256 + blocks.len().saturating_mul(160));
    doc_rels.push_str(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );

    let mut body = String::with_capacity(blocks.len().saturating_mul(1024).max(8192));
    if !title.trim().is_empty() {
        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:spacing w:after="200"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="32"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            escape_xml(title.trim())
        );
    }

    // Printable A4 area in EMUs (1 inch = 914,400 EMUs; ~6.1 in x 8.8 in printable)
    const MAX_CX_EMU: f64 = 5_577_840.0;
    const MAX_CY_EMU: f64 = 7_955_280.0;

    for (idx, block) in blocks.iter().enumerate() {
        let num = idx + 1;
        let _ = write!(
            doc_rels,
            r#"<Relationship Id="rImg{num}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image{num}.jpg"/>"#
        );

        if let Some(h) = &block.heading {
            if !h.trim().is_empty() {
                let _ = write!(
                    body,
                    r#"<w:p><w:pPr><w:spacing w:before="140" w:after="80"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="24"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                    escape_xml(h.trim())
                );
            }
        }
        if let Some(cap) = &block.caption {
            if !cap.trim().is_empty() {
                let _ = write!(
                    body,
                    r#"<w:p><w:pPr><w:spacing w:after="80"/></w:pPr><w:r><w:rPr><w:color w:val="555555"/><w:sz w:val="19"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                    escape_xml(cap.trim())
                );
            }
        }

        let w_emu_raw = (block.width_px.max(1) as f64) * 9525.0;
        let h_emu_raw = (block.height_px.max(1) as f64) * 9525.0;
        let scale = (MAX_CX_EMU / w_emu_raw)
            .min(MAX_CY_EMU / h_emu_raw)
            .min(1.0);
        let cx = ((w_emu_raw * scale).round() as u64).max(91_440);
        let cy = ((h_emu_raw * scale).round() as u64).max(91_440);

        let _ = write!(
            body,
            r#"<w:p><w:pPr><w:spacing w:after="140"/></w:pPr><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{num}" name="Picture {num}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="{num}" name="image{num}.jpg"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rImg{num}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
        );

        if block.page_break_after {
            body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#);
        }
    }

    doc_rels.push_str("</Relationships>");

    let document_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">
  <w:body>
    {body}
    <w:sectPr>
      <w:pgSz w:w="11906" w:h="16838"/>
      <w:pgMar w:top="850" w:right="850" w:bottom="850" w:left="850"/>
    </w:sectPr>
  </w:body>
</w:document>"#
    );

    let media_bytes: usize = blocks.iter().map(|b| b.jpeg_bytes.len()).sum();
    let est = content_types.len() + root_rels.len() + doc_rels.len() + document_xml.len() + media_bytes + 1024;
    let mut zip = StoredZipWriter::with_capacity(est, 4 + blocks.len());
    zip.add_file("[Content_Types].xml", content_types.as_bytes());
    zip.add_file("_rels/.rels", root_rels.as_bytes());
    zip.add_file("word/_rels/document.xml.rels", doc_rels.as_bytes());
    zip.add_file("word/document.xml", document_xml.as_bytes());
    let mut media_path = String::with_capacity(32);
    for (idx, block) in blocks.iter().enumerate() {
        media_path.clear();
        let _ = write!(media_path, "word/media/image{}.jpg", idx + 1);
        zip.add_file(&media_path, &block.jpeg_bytes);
    }
    zip.finish()
}

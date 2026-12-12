//! Bounded Undo/Redo history stack for Pure-Rust Whiteboard pages.
//!
//! Large binary blobs (`Image::data_url` and `PdfDocument::pages`) are stored
//! once in a side-table keyed by element ID so pushing a history snapshot on
//! every pen stroke or erase never clones multi-megabyte base64 strings.

use std::collections::HashMap;

use pdf_studio_core::whiteboard::{ElementKind, WhiteboardElement};

const MAX_HISTORY: usize = 80;

#[derive(Debug, Clone)]
enum StoredBlob {
    Image(String),
    PdfPages(Vec<String>),
}

#[derive(Debug, Clone, Default)]
pub struct HistoryStack {
    past: Vec<Vec<WhiteboardElement>>,
    future: Vec<Vec<WhiteboardElement>>,
    blobs: HashMap<String, StoredBlob>,
}

impl HistoryStack {
    fn strip_blobs(&mut self, elements: &[WhiteboardElement]) -> Vec<WhiteboardElement> {
        elements
            .iter()
            .map(|el| match &el.kind {
                ElementKind::Image {
                    data_url,
                    natural_width,
                    natural_height,
                    crop,
                } => {
                    if !data_url.is_empty() {
                        self.blobs
                            .entry(el.id.clone())
                            .or_insert_with(|| StoredBlob::Image(data_url.clone()));
                    }
                    WhiteboardElement {
                        id: el.id.clone(),
                        x: el.x,
                        y: el.y,
                        width: el.width,
                        height: el.height,
                        angle: el.angle,
                        seed: el.seed,
                        style: el.style.clone(),
                        kind: ElementKind::Image {
                            data_url: String::new(),
                            natural_width: *natural_width,
                            natural_height: *natural_height,
                            crop: *crop,
                        },
                        group_ids: el.group_ids.clone(),
                        locked: el.locked,
                        z_index: el.z_index,
                        updated_at: el.updated_at,
                    }
                }
                ElementKind::PdfDocument {
                    filename,
                    pages,
                    current_page,
                    total_pages,
                    natural_width,
                    natural_height,
                } => {
                    if !pages.is_empty() {
                        let non_empty = pages.iter().filter(|p| !p.is_empty()).count();
                        let should_update = match self.blobs.get(&el.id) {
                            Some(StoredBlob::PdfPages(existing)) => {
                                let existing_non_empty =
                                    existing.iter().filter(|p| !p.is_empty()).count();
                                pages.len() > existing.len() || non_empty > existing_non_empty
                            }
                            _ => true,
                        };
                        if should_update {
                            self.blobs
                                .insert(el.id.clone(), StoredBlob::PdfPages(pages.clone()));
                        }
                    }
                    WhiteboardElement {
                        id: el.id.clone(),
                        x: el.x,
                        y: el.y,
                        width: el.width,
                        height: el.height,
                        angle: el.angle,
                        seed: el.seed,
                        style: el.style.clone(),
                        kind: ElementKind::PdfDocument {
                            filename: filename.clone(),
                            pages: Vec::new(),
                            current_page: *current_page,
                            total_pages: *total_pages,
                            natural_width: *natural_width,
                            natural_height: *natural_height,
                        },
                        group_ids: el.group_ids.clone(),
                        locked: el.locked,
                        z_index: el.z_index,
                        updated_at: el.updated_at,
                    }
                }
                _ => el.clone(),
            })
            .collect()
    }

    fn restore_blobs(&self, mut elements: Vec<WhiteboardElement>) -> Vec<WhiteboardElement> {
        for el in &mut elements {
            match &mut el.kind {
                ElementKind::Image { data_url, .. } if data_url.is_empty() => {
                    if let Some(StoredBlob::Image(saved)) = self.blobs.get(&el.id) {
                        *data_url = saved.clone();
                    }
                }
                ElementKind::PdfDocument { pages, .. } if pages.is_empty() => {
                    if let Some(StoredBlob::PdfPages(saved)) = self.blobs.get(&el.id) {
                        *pages = saved.clone();
                    }
                }
                _ => {}
            }
        }
        elements
    }

    pub fn push(&mut self, snapshot: &[WhiteboardElement]) {
        let stripped = self.strip_blobs(snapshot);
        self.past.push(stripped);
        if self.past.len() > MAX_HISTORY {
            self.past.remove(0);
        }
        self.future.clear();
    }

    pub fn undo(&mut self, current: &[WhiteboardElement]) -> Option<Vec<WhiteboardElement>> {
        let prev = self.past.pop()?;
        let cur_stripped = self.strip_blobs(current);
        self.future.push(cur_stripped);
        Some(self.restore_blobs(prev))
    }

    pub fn redo(&mut self, current: &[WhiteboardElement]) -> Option<Vec<WhiteboardElement>> {
        let next = self.future.pop()?;
        let cur_stripped = self.strip_blobs(current);
        self.past.push(cur_stripped);
        Some(self.restore_blobs(next))
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
        self.blobs.clear();
    }
}

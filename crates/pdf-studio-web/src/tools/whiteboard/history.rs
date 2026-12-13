//! Bounded Undo/Redo history stack for Pure-Rust Whiteboard pages.
//!
//! Large binary blobs (`Image::data_url` and `PdfDocument::pages`) are stored
//! once in a side-table keyed by element ID so pushing a history snapshot on
//! every pen stroke or erase never clones multi-megabyte base64 strings.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use pdf_studio_core::whiteboard::{ElementKind, WhiteboardElement};

const MAX_HISTORY: usize = 80;

#[derive(Debug, Clone)]
enum StoredBlob {
    Image(String),
    PdfPages(Vec<String>),
}

#[derive(Debug, Clone, Default)]
pub struct HistoryStack {
    past: VecDeque<Vec<Arc<WhiteboardElement>>>,
    future: Vec<Vec<Arc<WhiteboardElement>>>,
    blobs: HashMap<String, StoredBlob>,
    arc_cache: HashMap<String, (u64, Arc<WhiteboardElement>)>,
}

impl HistoryStack {
    fn record_image_blob(&mut self, id: &str, data_url: &str) {
        if data_url.is_empty() {
            return;
        }
        match self.blobs.get_mut(id) {
            Some(StoredBlob::Image(existing)) => {
                if existing.len() != data_url.len() || existing != data_url {
                    *existing = data_url.to_string();
                }
            }
            _ => {
                self.blobs
                    .insert(id.to_string(), StoredBlob::Image(data_url.to_string()));
            }
        }
    }

    fn merge_pdf_pages_blob(&mut self, id: &str, pages: &[String]) {
        if pages.is_empty() {
            return;
        }
        match self.blobs.get_mut(id) {
            Some(StoredBlob::PdfPages(existing)) => {
                if pages.len() > existing.len() {
                    existing.resize(pages.len(), String::new());
                }
                for (idx, slot) in pages.iter().enumerate() {
                    if !slot.is_empty()
                        && (existing[idx].is_empty() || existing[idx].len() != slot.len())
                    {
                        existing[idx] = slot.clone();
                    }
                }
            }
            _ => {
                self.blobs
                    .insert(id.to_string(), StoredBlob::PdfPages(pages.to_vec()));
            }
        }
    }

    fn strip_blobs(&mut self, elements: &[WhiteboardElement]) -> Vec<Arc<WhiteboardElement>> {
        let mut out = Vec::with_capacity(elements.len());
        for el in elements {
            if el.updated_at != 0 {
                if let Some((cached_ts, cached_arc)) = self.arc_cache.get(&el.id) {
                    if *cached_ts == el.updated_at {
                        out.push(Arc::clone(cached_arc));
                        continue;
                    }
                }
            }
            let stripped = match &el.kind {
                ElementKind::Image {
                    data_url,
                    natural_width,
                    natural_height,
                    crop,
                } => {
                    self.record_image_blob(&el.id, data_url);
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
                    self.merge_pdf_pages_blob(&el.id, pages);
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
            };
            let arc = Arc::new(stripped);
            if el.updated_at != 0 {
                self.arc_cache
                    .insert(el.id.clone(), (el.updated_at, Arc::clone(&arc)));
            }
            out.push(arc);
        }
        out
    }

    fn restore_blobs(&self, elements: Vec<Arc<WhiteboardElement>>) -> Vec<WhiteboardElement> {
        let mut out = Vec::with_capacity(elements.len());
        for arc in elements {
            let mut el = (*arc).clone();
            match &mut el.kind {
                ElementKind::Image { data_url, .. } => {
                    if data_url.is_empty() {
                        if let Some(StoredBlob::Image(saved)) = self.blobs.get(&el.id) {
                            *data_url = saved.clone();
                        }
                    }
                }
                ElementKind::PdfDocument { pages, .. } => {
                    if let Some(StoredBlob::PdfPages(saved)) = self.blobs.get(&el.id) {
                        if pages.is_empty() {
                            *pages = saved.clone();
                        } else {
                            if saved.len() > pages.len() {
                                pages.resize(saved.len(), String::new());
                            }
                            for (idx, slot) in saved.iter().enumerate() {
                                if pages[idx].is_empty() && !slot.is_empty() {
                                    pages[idx] = slot.clone();
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
            out.push(el);
        }
        out
    }

    pub fn push(&mut self, snapshot: &[WhiteboardElement]) {
        let stripped = self.strip_blobs(snapshot);
        self.past.push_back(stripped);
        if self.past.len() > MAX_HISTORY {
            self.past.pop_front();
        }
        self.future.clear();
    }

    pub fn undo(&mut self, current: &[WhiteboardElement]) -> Option<Vec<WhiteboardElement>> {
        let prev = self.past.pop_back()?;
        let cur_stripped = self.strip_blobs(current);
        self.future.push(cur_stripped);
        Some(self.restore_blobs(prev))
    }

    pub fn redo(&mut self, current: &[WhiteboardElement]) -> Option<Vec<WhiteboardElement>> {
        let next = self.future.pop()?;
        let cur_stripped = self.strip_blobs(current);
        self.past.push_back(cur_stripped);
        Some(self.restore_blobs(next))
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
        self.blobs.clear();
        self.arc_cache.clear();
    }
}

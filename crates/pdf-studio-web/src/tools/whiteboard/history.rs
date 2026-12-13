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
    /// Reusable stripped element cache keyed by element ID -> (updated_at, Arc) so
    /// pushing a snapshot after a pen stroke does zero String allocations on cache hits.
    cache: HashMap<String, (u64, Arc<WhiteboardElement>)>,
}

impl HistoryStack {
    fn strip_blobs(&mut self, elements: &[WhiteboardElement]) -> Vec<Arc<WhiteboardElement>> {
        let mut out = Vec::with_capacity(elements.len());
        for el in elements {
            if let Some((cached_ts, cached)) = self.cache.get(el.id.as_str()) {
                if *cached_ts == el.updated_at {
                    out.push(Arc::clone(cached));
                    continue;
                }
            }
            let stripped = match &el.kind {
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
            };
            let arc = Arc::new(stripped);
            if self.cache.len() > 4096 {
                self.cache.clear();
            }
            self.cache.insert(el.id.clone(), (el.updated_at, Arc::clone(&arc)));
            out.push(arc);
        }
        out
    }

    fn restore_blobs(&self, elements: Vec<Arc<WhiteboardElement>>) -> Vec<WhiteboardElement> {
        let mut out = Vec::with_capacity(elements.len());
        for arc in elements {
            let mut el = (*arc).clone();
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

    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
        self.blobs.clear();
        self.cache.clear();
    }
}

//! Bounded in-memory, session-only delta Undo/Redo history stack for Pure-Rust Whiteboard pages.
//!
//! Stores only the incremental per-action element delta (added/removed/modified elements)
//! rather than full-page `Vec<WhiteboardElement>` snapshots, keeping memory and Undo/Redo
//! time O(delta) regardless of how many strokes accumulate on a page.
//! Large binary blobs (`Image::data_url` and `PdfDocument::pages`) live once in a side-table
//! keyed by element ID so history steps never clone multi-megabyte base64 strings.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use pdf_studio_core::whiteboard::{ElementKind, WhiteboardElement};

const MAX_HISTORY: usize = 64;

#[derive(Debug, Clone)]
enum StoredBlob {
    Image(String),
    PdfPages(Vec<String>),
}

#[derive(Debug, Clone, Default)]
struct HistoryDelta {
    undo_remove_ids: Vec<String>,
    undo_restore: Vec<Arc<WhiteboardElement>>,
    redo_remove_ids: Vec<String>,
    redo_restore: Vec<Arc<WhiteboardElement>>,
}

impl HistoryDelta {
    fn is_empty(&self) -> bool {
        self.undo_remove_ids.is_empty()
            && self.undo_restore.is_empty()
            && self.redo_remove_ids.is_empty()
            && self.redo_restore.is_empty()
    }
}

#[derive(Debug, Clone, Default)]
pub struct HistoryStack {
    past: VecDeque<HistoryDelta>,
    future: Vec<HistoryDelta>,
    /// Single pending pre-mutation baseline for callers that invoke `push(&before)` before mutating.
    pending_before: Option<Vec<Arc<WhiteboardElement>>>,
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

    fn strip_one(&mut self, el: &WhiteboardElement) -> Arc<WhiteboardElement> {
        if el.updated_at != 0 {
            if let Some((cached_ts, cached_arc)) = self.arc_cache.get(&el.id) {
                if *cached_ts == el.updated_at {
                    return Arc::clone(cached_arc);
                }
            }
        }
        let stripped = match &el.kind {
            ElementKind::Image {
                data_url,
                natural_width,
                natural_height,
                crop,
                asset_id,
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
                        asset_id: asset_id.clone(),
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
                asset_id,
                cover_asset_id,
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
                        asset_id: asset_id.clone(),
                        cover_asset_id: cover_asset_id.clone(),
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
        arc
    }

    fn strip_blobs(&mut self, elements: &[WhiteboardElement]) -> Vec<Arc<WhiteboardElement>> {
        let mut out = Vec::with_capacity(elements.len());
        for el in elements {
            out.push(self.strip_one(el));
        }
        out
    }

    fn restore_one(&self, arc: &Arc<WhiteboardElement>) -> WhiteboardElement {
        let mut el = (**arc).clone();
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
        el
    }

    fn compute_delta(
        before: &[Arc<WhiteboardElement>],
        after: &[Arc<WhiteboardElement>],
    ) -> HistoryDelta {
        let mut before_map: HashMap<&str, &Arc<WhiteboardElement>> =
            HashMap::with_capacity(before.len());
        for b in before {
            before_map.insert(b.id.as_str(), b);
        }
        let mut after_ids: HashSet<&str> = HashSet::with_capacity(after.len());
        let mut delta = HistoryDelta::default();

        for a in after {
            after_ids.insert(a.id.as_str());
            match before_map.get(a.id.as_str()) {
                None => {
                    delta.undo_remove_ids.push(a.id.clone());
                    delta.redo_restore.push(Arc::clone(a));
                }
                Some(&b) => {
                    if !Arc::ptr_eq(b, a) {
                        delta.undo_restore.push(Arc::clone(b));
                        delta.redo_restore.push(Arc::clone(a));
                    }
                }
            }
        }
        for b in before {
            if !after_ids.contains(b.id.as_str()) {
                delta.undo_restore.push(Arc::clone(b));
                delta.redo_remove_ids.push(b.id.clone());
            }
        }
        delta
    }

    fn push_delta_bounded(&mut self, delta: HistoryDelta) {
        if delta.is_empty() {
            return;
        }
        self.past.push_back(delta);
        if self.past.len() > MAX_HISTORY {
            self.past.pop_front();
        }
    }

    fn apply_patch(
        &self,
        current: &[WhiteboardElement],
        remove_ids: &[String],
        restore: &[Arc<WhiteboardElement>],
    ) -> Vec<WhiteboardElement> {
        let remove_set: HashSet<&str> = remove_ids.iter().map(|s| s.as_str()).collect();
        let mut replace_map: HashMap<&str, &Arc<WhiteboardElement>> =
            HashMap::with_capacity(restore.len());
        for arc in restore {
            replace_map.insert(arc.id.as_str(), arc);
        }

        let mut out = Vec::with_capacity(current.len() + restore.len());
        let mut seen: HashSet<&str> = HashSet::with_capacity(current.len());
        for el in current {
            if remove_set.contains(el.id.as_str()) {
                continue;
            }
            seen.insert(el.id.as_str());
            if let Some(&rep) = replace_map.get(el.id.as_str()) {
                out.push(self.restore_one(rep));
            } else {
                out.push(el.clone());
            }
        }
        for arc in restore {
            if !seen.contains(arc.id.as_str()) {
                out.push(self.restore_one(arc));
            }
        }
        out
    }

    /// Records a pre-mutation checkpoint; converts the previous pending baseline into
    /// a compact `HistoryDelta` so `past` stores only per-action diffs.
    pub fn push(&mut self, snapshot: &[WhiteboardElement]) {
        let cur = self.strip_blobs(snapshot);
        if let Some(prev) = self.pending_before.replace(cur.clone()) {
            let delta = Self::compute_delta(&prev, &cur);
            self.push_delta_bounded(delta);
        }
        self.future.clear();
    }

    /// Pure O(1) delta commit for appending a single newly drawn element (e.g. Pencil stroke)
    /// without scanning or cloning existing page elements.
    #[allow(dead_code)]
    pub fn record_added(&mut self, added: &WhiteboardElement, current_before_add: &[WhiteboardElement]) {
        if let Some(prev) = self.pending_before.take() {
            let cur = self.strip_blobs(current_before_add);
            let delta = Self::compute_delta(&prev, &cur);
            self.push_delta_bounded(delta);
        }
        let arc = self.strip_one(added);
        self.push_delta_bounded(HistoryDelta {
            undo_remove_ids: vec![added.id.clone()],
            undo_restore: Vec::new(),
            redo_remove_ids: Vec::new(),
            redo_restore: vec![arc],
        });
        self.future.clear();
    }

    pub fn undo(&mut self, current: &[WhiteboardElement]) -> Option<Vec<WhiteboardElement>> {
        if let Some(prev) = self.pending_before.take() {
            let cur_stripped = self.strip_blobs(current);
            let delta = Self::compute_delta(&prev, &cur_stripped);
            if !delta.is_empty() {
                let next = self.apply_patch(current, &delta.undo_remove_ids, &delta.undo_restore);
                self.future.push(delta);
                return Some(next);
            }
        }
        while let Some(delta) = self.past.pop_back() {
            if delta.is_empty() {
                continue;
            }
            let next = self.apply_patch(current, &delta.undo_remove_ids, &delta.undo_restore);
            self.future.push(delta);
            return Some(next);
        }
        None
    }

    pub fn redo(&mut self, current: &[WhiteboardElement]) -> Option<Vec<WhiteboardElement>> {
        if let Some(prev) = self.pending_before.take() {
            let cur_stripped = self.strip_blobs(current);
            let delta = Self::compute_delta(&prev, &cur_stripped);
            self.push_delta_bounded(delta);
        }
        while let Some(delta) = self.future.pop() {
            if delta.is_empty() {
                continue;
            }
            let next = self.apply_patch(current, &delta.redo_remove_ids, &delta.redo_restore);
            self.push_delta_bounded(delta);
            return Some(next);
        }
        None
    }

    pub fn can_undo(&self) -> bool {
        self.pending_before.is_some() || !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
        self.pending_before = None;
        self.blobs.clear();
        self.arc_cache.clear();
    }
}

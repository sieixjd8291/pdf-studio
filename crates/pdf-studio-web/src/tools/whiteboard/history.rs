//! Bounded Undo/Redo history stack for Pure-Rust Whiteboard pages.

use pdf_studio_core::whiteboard::WhiteboardElement;

const MAX_HISTORY: usize = 80;

#[derive(Debug, Clone, Default)]
pub struct HistoryStack {
    past: Vec<Vec<WhiteboardElement>>,
    future: Vec<Vec<WhiteboardElement>>,
}

impl HistoryStack {
    pub fn push(&mut self, snapshot: Vec<WhiteboardElement>) {
        self.past.push(snapshot);
        if self.past.len() > MAX_HISTORY {
            self.past.remove(0);
        }
        self.future.clear();
    }

    pub fn undo(&mut self, current: Vec<WhiteboardElement>) -> Option<Vec<WhiteboardElement>> {
        let prev = self.past.pop()?;
        self.future.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: Vec<WhiteboardElement>) -> Option<Vec<WhiteboardElement>> {
        let next = self.future.pop()?;
        self.past.push(current);
        Some(next)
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
    }
}

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

#[derive(Debug, Clone)]
pub struct ClipboardHistory {
    pub items: Vec<String>,
    last_change_count: isize,
    pub copied_feedback_idx: Option<(usize, std::time::Instant)>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            last_change_count: -1,
            copied_feedback_idx: None,
        }
    }
}

impl ClipboardHistory {
    /// Polls macOS general pasteboard (cheap changeCount check, zero overhead when unchanged).
    pub fn poll(&mut self, enabled: bool) {
        let pb = NSPasteboard::generalPasteboard();
        let count = pb.changeCount();
        if count == self.last_change_count {
            return;
        }
        self.last_change_count = count;
        if !enabled {
            return;
        }

        let text = unsafe { pb.stringForType(NSPasteboardTypeString) };
        if let Some(ns_str) = text {
            let s = ns_str.to_string();
            let cleaned = s.trim();
            if cleaned.is_empty() {
                return;
            }
            let single_line: String = cleaned
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if single_line.is_empty() {
                return;
            }

            // Deduplicate and move to top (keep max 3 recent items for clean compact view)
            self.items.retain(|existing| existing != &single_line);
            self.items.insert(0, single_line);
            self.items.truncate(3);
        }
    }

    pub fn copy_item(&mut self, index: usize) {
        let Some(text) = self.items.get(index).cloned() else {
            return;
        };
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        let ns = NSString::from_str(&text);
        unsafe {
            pb.setString_forType(&ns, NSPasteboardTypeString);
        }
        self.last_change_count = pb.changeCount();
        self.copied_feedback_idx = Some((index, std::time::Instant::now()));
    }

    pub fn delete_item(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
            self.copied_feedback_idx = None;
        }
    }

    pub fn clear_all(&mut self) {
        self.items.clear();
        self.copied_feedback_idx = None;
    }
}

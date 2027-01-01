//! Small things that pages ask Windows to do.

use std::path::Path;

use gpui::{App, ClipboardItem};

/// Opens a folder in File Explorer, or the nearest one above it that exists.
pub fn open_folder(path: &Path, cx: &App) {
    if let Some(folder) = path.ancestors().find(|folder| folder.is_dir()) {
        cx.open_with_system(folder);
    }
}

pub fn copy(text: impl Into<String>, cx: &App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
}

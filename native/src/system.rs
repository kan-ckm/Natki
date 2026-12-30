// the computer's own file pickers and clipboard

use std::path::PathBuf;

// a file to open, from the system's picker
pub(crate) async fn pick_file(title: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title(title).add_filter(kind, extensions).pick_file().await.map(|f| f.path().to_path_buf())
}

// multiple files to open in-place without copying
pub(crate) async fn pick_files(title: &str, kind: &str, extensions: &[&str]) -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .pick_files()
        .await
        .map(|list| list.into_iter().map(|f| f.path().to_path_buf()).collect())
        .unwrap_or_default()
}

// the same, for code already off the main thread that can wait on the picker
pub(crate) fn pick_file_now(title: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).add_filter(kind, extensions).pick_file()
}

pub(crate) async fn pick_folder(title: &str) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title(title).pick_folder().await.map(|f| f.path().to_path_buf())
}

// where to save a new file, suggesting a name
pub(crate) async fn save_file(title: &str, name: &str, kind: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new().set_title(title).set_file_name(name).add_filter(kind, extensions).save_file().await.map(|f| f.path().to_path_buf())
}

pub(crate) fn copy_text(text: String) -> bool {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok()
}

pub(crate) fn paste_text() -> Option<String> {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()
}

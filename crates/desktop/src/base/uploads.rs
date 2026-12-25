use std::path::PathBuf;

use shed_ui_core::fmt::is_picture;

use crate::base::prefs::folder;

/// Where a sent picture is, when this computer has it.
pub fn picture(upload: &str) -> Option<PathBuf> {
    kept(upload).filter(|_| is_picture(upload))
}

/// Where an upload is, when this computer has it.
pub fn kept(upload: &str) -> Option<PathBuf> {
    let whole = upload.contains('/') && !upload.split('/').any(|p| p.is_empty() || p.starts_with('.'));
    let path = folder().join("uploads").join(upload);
    (whole && path.is_file()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_inside_the_uploads_are_shown() {
        for bad in ["../token.png", "x.png", "a//b.png", "a/.b.png"] {
            assert!(picture(bad).is_none(), "{bad}");
        }
    }
}

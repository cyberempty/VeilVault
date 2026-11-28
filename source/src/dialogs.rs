//! Native file dialogs (Windows). On other systems a test stub reads VV_PICK.

use std::path::PathBuf;

pub type Filter<'a> = (&'a str, &'a [&'a str]);

#[cfg(windows)]
mod imp {
    use super::*;

    fn base(title: &str, filters: &[Filter]) -> rfd::FileDialog {
        let mut d = rfd::FileDialog::new().set_title(title);
        for (name, exts) in filters {
            d = d.add_filter(*name, exts);
        }
        d
    }

    pub fn pick_file(title: &str, filters: &[Filter]) -> Option<PathBuf> {
        base(title, filters).pick_file()
    }

    pub fn pick_folder(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().set_title(title).pick_folder()
    }

    pub fn save_file(title: &str, name: &str, filters: &[Filter]) -> Option<PathBuf> {
        base(title, filters).set_file_name(name).save_file()
    }

    pub fn alert(title: &str, text: &str) {
        let _ = rfd::MessageDialog::new().set_title(title).set_description(text).set_level(rfd::MessageLevel::Error).show();
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    // Test stub: VV_PICK_FILE / VV_PICK_FOLDER / VV_SAVE_DIR answer the dialogs.
    fn env(k: &str) -> Option<PathBuf> {
        std::env::var_os(k).map(PathBuf::from)
    }

    pub fn pick_file(_: &str, _: &[Filter]) -> Option<PathBuf> {
        env("VV_PICK_FILE")
    }

    pub fn pick_folder(_: &str) -> Option<PathBuf> {
        env("VV_PICK_FOLDER")
    }

    pub fn save_file(_: &str, name: &str, _: &[Filter]) -> Option<PathBuf> {
        env("VV_SAVE_DIR").map(|p| p.join(name))
    }

    pub fn alert(title: &str, text: &str) {
        eprintln!("{title}: {text}");
    }
}

pub use imp::*;

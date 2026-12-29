//! Where Mite keeps what it remembers. Usually that is a folder of the user; a
//! portable copy has a folder named `data` beside it and leaves everything there.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const BESIDE: &str = "data";

/// None only if Windows does not say where such things belong.
pub fn folder() -> Option<PathBuf> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    let find = || {
        let exe = std::env::current_exe().ok();
        beside(exe.as_deref()?.parent()?).or_else(usual)
    };
    FOLDER.get_or_init(find).clone()
}

/// That of a copy which is not portable.
pub fn usual() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(crate::APP_ID))
}

fn beside(program: &Path) -> Option<PathBuf> {
    Some(program.join(BESIDE)).filter(|dir| dir.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_beside_the_program_is_used() {
        let dir = std::env::temp_dir().join(format!("mite-portable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(beside(&dir), None);
        std::fs::create_dir(dir.join(BESIDE)).unwrap();
        assert_eq!(beside(&dir), Some(dir.join(BESIDE)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

//! Folders for temporary files that no other account of the computer can read or prepare.

use std::hash::{BuildHasher as _, RandomState};
use std::path::PathBuf;

/// Text that can't be guessed: the hasher's keys come from the system's random source.
pub(crate) fn random() -> String {
    format!("{:016x}{:016x}", RandomState::new().hash_one(0), RandomState::new().hash_one(1))
}

/// Makes a new folder in the system's temporary one, named after `what`, for this account only. Its
/// name can't be guessed, and one that is already there is never used.
pub fn folder(what: &str) -> std::io::Result<PathBuf> {
    let path = std::env::temp_dir().join(format!("crawlcraft-{what}-{}", random()));
    #[cfg_attr(not(unix), expect(unused_mut))]
    let mut new = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    new.create(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn each_folder_is_new_and_for_this_account_only() {
        let (a, b) = (super::folder("test").expect("folder"), super::folder("test").expect("folder"));
        assert_ne!(a, b);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&a).expect("folder").permissions().mode() & 0o777, 0o700);
        }
        for dir in [a, b] {
            std::fs::remove_dir(dir).expect("removed");
        }
    }
}

//! Reading and writing the small files kept in the settings folder. A file is written under a
//! temporary name and then renamed over the old one, so a crash mid-write leaves the old file
//! whole. A file that won't parse is copied to `.bak` before the defaults are used, so the next
//! save can't replace it unseen.

use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::i18n::tr_args;

/// Replaces the file at `path` with `text`; the old file stays whole if this fails.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, text)?;
    std::fs::rename(&part, path)
}

/// The saved value at `path`, or the default when there is no file. A file that can't be parsed
/// is copied to `.bak` and the defaults are used; the message, if any, says so.
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> (T, Option<String>) {
    let name = file_name(path);
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(value) => (value, None),
            Err(_) => (T::default(), Some(set_aside(path, &name))),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => (T::default(), None),
        Err(_) => (T::default(), Some(tr_args("{0} couldn't be read, so its defaults are used.", &[&name]))),
    }
}

/// Copies a file that won't parse to `.bak`, and says where the copy is.
fn set_aside(path: &Path, name: &str) -> String {
    let bak = path.with_extension("bak");
    match std::fs::copy(path, &bak) {
        Ok(_) => tr_args("{0} couldn't be read, so its defaults are used. A copy is kept as {1}.", &[name, &file_name(&bak)]),
        Err(_) => tr_args("{0} couldn't be read, so its defaults are used, and no copy could be kept.", &[name]),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_will_not_parse_is_kept_and_said_so() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-saved-parse-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, "{ not json").unwrap();
        let (value, problem) = load_json::<Vec<String>>(&file);
        assert!(value.is_empty(), "the defaults are used");
        assert!(problem.is_some(), "and the person is told");
        assert_eq!(std::fs::read_to_string(dir.join("settings.bak")).unwrap(), "{ not json");
        _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_write_leaves_the_old_file_whole() {
        let dir = std::env::temp_dir().join(format!("crawlcraft-saved-write-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, r#"["kept"]"#).unwrap();
        // The temporary file can't be written, as when the disk is full or the folder is read-only.
        std::fs::create_dir(dir.join("settings.part")).unwrap();
        assert!(write_atomic(&file, "[]").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"["kept"]"#);
        _ = std::fs::remove_dir_all(&dir);
    }
}

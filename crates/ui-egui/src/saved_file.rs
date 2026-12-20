//! Reading the small files kept in the settings folder. One that won't parse is copied to `.bak`
//! before the defaults are used, so the next save can't replace it unseen.

use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::i18n::tr_args;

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
}

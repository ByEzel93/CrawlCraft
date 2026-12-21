//! A library of presets: saved settings with a name and a note, kept for use again. The same kind of
//! list holds the AI prompts a person saves; each list keeps its own file.

use serde::{Deserialize, Serialize};

/// Most presets a list keeps.
pub const MAX_PRESETS: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset<T> {
    pub name: String,
    /// What it is for, in the person's own words.
    pub comments: String,
    pub item: T,
}

/// Reads presets from a file's text: a list of them, or one alone. Returns those that could be read
/// and how many there were.
pub fn read<T: serde::de::DeserializeOwned + Default>(text: &str) -> Result<(Vec<Preset<T>>, usize), String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let values = match value {
        serde_json::Value::Array(list) => list,
        v @ serde_json::Value::Object(_) => vec![v],
        _ => return Err("Not a preset JSON format".into()),
    };
    let attempted = values.len();
    let read: Vec<Preset<T>> = values.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
    if read.is_empty() && attempted > 0 {
        return Err("Not a preset JSON format".into());
    }
    Ok((read, attempted))
}

/// `name`, or `name 2`, `name 3`... when one of `taken` already has it.
pub fn free_name<'a>(name: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    let name = name.trim();
    let used = |n: &str| taken.clone().any(|t| t.trim() == n);
    if !used(name) {
        return name.to_string();
    }
    (2..).map(|n| format!("{name} {n}")).find(|n| !used(n)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_one_preset_or_a_list_is_read_and_bad_entries_are_counted() {
        let one = r#"{"name":"A","comments":"c","item":5}"#;
        let (read_one, n) = read::<u32>(one).unwrap();
        assert_eq!((read_one.len(), n), (1, 1));
        let list = r#"[{"name":"A","item":5},{"name":"B","item":"not a number"}]"#;
        let (read_list, n) = read::<u32>(list).unwrap();
        assert!(read_list.len() < n);
        assert!(read::<u32>("[1, 2]").is_err());
        assert!(read::<u32>("\"text\"").is_err());
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let taken = ["Intent", "Intent 2"];
        let name = free_name("Intent", taken.iter().copied());
        assert!(!taken.contains(&name.as_str()) && name.starts_with("Intent"));
        assert_eq!(free_name("Other", taken.iter().copied()), "Other");
    }
}

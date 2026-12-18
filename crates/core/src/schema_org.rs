//! The names schema.org's vocabulary defines (`data/schema-org.txt`, made from its release file).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const DATA: &str = include_str!("../data/schema-org.txt");

/// Names by how they're written, and in lower case for a check that ignores case.
struct Names {
    /// Each type with the types right above it.
    types: HashMap<&'static str, Vec<&'static str>>,
    properties: HashSet<&'static str>,
    lower_types: HashSet<String>,
    lower_properties: HashSet<String>,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    let mut n = Names { types: HashMap::new(), properties: HashSet::new(), lower_types: HashSet::new(), lower_properties: HashSet::new() };
    for line in DATA.lines() {
        let mut words = line.split(' ');
        match (words.next(), words.next()) {
            (Some("C"), Some(name)) => {
                n.lower_types.insert(name.to_lowercase());
                n.types.insert(name, words.collect());
            }
            (Some("P"), Some(name)) => {
                n.lower_properties.insert(name.to_lowercase());
                n.properties.insert(name);
            }
            _ => {}
        }
    }
    n
});

pub fn is_type(name: &str, case_sensitive: bool) -> bool {
    if case_sensitive { NAMES.types.contains_key(name) } else { NAMES.lower_types.contains(&name.to_lowercase()) }
}

/// Also an action's `-input` and `-output` notes on a property.
pub fn is_property(name: &str, case_sensitive: bool) -> bool {
    let name = name.strip_suffix("-input").or_else(|| name.strip_suffix("-output")).unwrap_or(name);
    if case_sensitive { NAMES.properties.contains(name) } else { NAMES.lower_properties.contains(&name.to_lowercase()) }
}

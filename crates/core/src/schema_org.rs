//! The names schema.org's vocabulary defines (`data/schema-org.txt`, made from its release file).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const DATA: &str = include_str!("../data/schema-org.txt");

/// Names by how they're written, and in lower case for a check that ignores case.
struct Names {
    /// Each type with the types right above it.
    types: HashMap<&'static str, Vec<&'static str>>,
    properties: HashSet<&'static str>,
    /// How a type is really written.
    lower_types: HashMap<String, &'static str>,
    lower_properties: HashSet<String>,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    let mut n = Names { types: HashMap::new(), properties: HashSet::new(), lower_types: HashMap::new(), lower_properties: HashSet::new() };
    for line in DATA.lines() {
        let mut words = line.split(' ');
        match (words.next(), words.next()) {
            (Some("C"), Some(name)) => {
                n.lower_types.insert(name.to_lowercase(), name);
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
    type_named(name, case_sensitive).is_some()
}

fn type_named(name: &str, case_sensitive: bool) -> Option<&'static str> {
    if case_sensitive { NAMES.types.get_key_value(name).map(|(n, _)| *n) } else { NAMES.lower_types.get(&name.to_lowercase()).copied() }
}

/// Whether a type is one of `on` or under one, without passing one of `not` on the way up.
pub fn is_under(name: &str, on: &[&str], not: &[&str], case_sensitive: bool) -> bool {
    let mut above: Vec<&str> = type_named(name, case_sensitive).into_iter().collect();
    while let Some(t) = above.pop() {
        if on.contains(&t) {
            return true;
        }
        if !not.contains(&t) {
            above.extend(NAMES.types.get(t).into_iter().flatten());
        }
    }
    false
}

/// Also an action's `-input` and `-output` notes on a property.
pub fn is_property(name: &str, case_sensitive: bool) -> bool {
    let name = name.strip_suffix("-input").or_else(|| name.strip_suffix("-output")).unwrap_or(name);
    if case_sensitive { NAMES.properties.contains(name) } else { NAMES.lower_properties.contains(&name.to_lowercase()) }
}

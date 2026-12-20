//! Reading fields of JSON values without a panic.
//!
//! The answers of the APIs and browsers CrawlCraft talks to are read as `serde_json` values, and
//! a field they lack is not an error: it reads as null, as `value["key"]` does.

use serde_json::Value;

/// Null, what a value gives for a field it lacks.
static NULL: Value = Value::Null;

/// One field of a JSON value, read the way `value[key]` reads it, but without indexing: a missing
/// key, or a value that is not an object or array, gives null.
pub trait Field {
    /// The field at `key`: an object's key or an array's position.
    fn field(&self, key: impl serde_json::value::Index) -> &Value;
}

impl Field for Value {
    fn field(&self, key: impl serde_json::value::Index) -> &Value {
        self.get(key).unwrap_or(&NULL)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Field;

    #[test]
    fn a_missing_field_is_null_and_the_chain_stops_there() {
        let v = json!({ "data": [ { "embedding": 1 } ] });
        assert_eq!(v.field("data").field(0).field("embedding").as_i64(), Some(1));
        assert!(v.field("nope").field("deeper").is_null());
        assert!(v.field("data").field(9).is_null());
    }
}

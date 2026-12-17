//! Structured data in a page: JSON-LD blocks (checked to be valid JSON), microdata and RDFa.

use crate::html::Scanned;
use crate::page::StructuredData;

/// Counts the structured data a scan found and names its types.
pub fn read(s: &Scanned) -> StructuredData {
    let mut d = StructuredData { microdata: s.microdata_items, rdfa: s.rdfa_items, ..StructuredData::default() };
    let mut types: Vec<String> = Vec::new();
    for block in &s.jsonld {
        d.jsonld += 1;
        match serde_json::from_str::<serde_json::Value>(block.trim()) {
            Ok(v) => collect_types(&v, &mut types),
            Err(_) => d.parse_errors += 1,
        }
    }
    types.extend(s.item_types.iter().cloned());
    for t in types {
        let short = short_type(&t);
        if !short.is_empty() && !d.types.iter().any(|x| x == short) {
            d.types.push(short.to_string());
        }
    }
    d
}

/// `https://schema.org/Product` or `schema:Product` → `Product`.
fn short_type(t: &str) -> &str {
    t.trim().rsplit(['/', ':', '#']).next().unwrap_or("")
}

fn collect_types(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Array(items) => items.iter().for_each(|i| collect_types(i, out)),
        serde_json::Value::Object(map) => {
            match map.get("@type") {
                Some(serde_json::Value::String(t)) => out.push(t.clone()),
                Some(serde_json::Value::Array(ts)) => out.extend(ts.iter().filter_map(|t| t.as_str().map(str::to_string))),
                _ => {}
            }
            for (k, child) in map {
                if k != "@type" && k != "@context" {
                    collect_types(child, out);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_json_ld_is_a_parse_error_and_types_are_named() {
        let s = Scanned {
            jsonld: vec![r#"{"@type":"Product","offers":{"@type":"Offer"}}"#.into(), "{ broken".into()],
            item_types: vec!["https://schema.org/Product".into()],
            ..Scanned::default()
        };
        let d = read(&s);
        assert_eq!((d.jsonld, d.parse_errors), (2, 1));
        assert!(d.types.contains(&"Product".to_string()) && d.types.contains(&"Offer".to_string()));
        assert_eq!(d.types.iter().filter(|t| *t == "Product").count(), 1);
    }
}

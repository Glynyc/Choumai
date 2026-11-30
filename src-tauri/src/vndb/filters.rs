//! Batched VNDB filters: one request covers up to `BATCH` entities.

use serde_json::{json, Value};

/// IDs per batched filter. Keeps requests small enough for VNDB's 3 s limit.
pub const BATCH: usize = 100;

/// `["id","=",x]`, or `["or", ["id","=",a], ["id","=",b], …]` for several.
pub fn ids(ids: &[String]) -> Value {
    match ids {
        [one] => json!(["id", "=", one]),
        many => {
            let mut v = vec![json!("or")];
            v.extend(many.iter().map(|id| json!(["id", "=", id])));
            Value::Array(v)
        }
    }
}

/// Releases/characters of any of these VNs: `["vn","=", <ids filter>]`.
pub fn by_vn(vn_ids: &[String]) -> Value {
    json!(["vn", "=", ids(vn_ids)])
}

/// Splits IDs into request-sized batches (deduplicated, order kept).
pub fn batches(all: &[String]) -> Vec<Vec<String>> {
    let mut seen = std::collections::HashSet::new();
    let uniq: Vec<String> = all.iter().filter(|i| seen.insert(i.as_str())).cloned().collect();
    uniq.chunks(BATCH).map(|c| c.to_vec()).collect()
}

/// Normalises user input like "v17", "V17", "https://vndb.org/v17/foo" to "v17".
pub fn parse_vn_id(input: &str) -> Option<String> {
    let s = input.trim();
    let tail = s.rsplit_once("vndb.org/").map(|(_, t)| t).unwrap_or(s);
    let tail = tail.split(['/', '?', '#']).next()?;
    let digits = tail.strip_prefix(['v', 'V'])?;
    if digits.is_empty() || digits.len() > 9 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n: u32 = digits.parse().ok()?;
    (n > 0).then(|| format!("v{n}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn builds_single_and_or_filters() {
        assert_eq!(ids(&s(&["v1"])), json!(["id", "=", "v1"]));
        assert_eq!(ids(&s(&["v1", "v2"])), json!(["or", ["id", "=", "v1"], ["id", "=", "v2"]]));
        assert_eq!(by_vn(&s(&["v1", "v2"])), json!(["vn", "=", ["or", ["id", "=", "v1"], ["id", "=", "v2"]]]));
    }

    #[test]
    fn batches_dedupe_and_cap_at_100() {
        let many: Vec<String> = (0..250).map(|i| format!("v{}", i % 230)).collect();
        let b = batches(&many);
        assert_eq!(b.iter().map(Vec::len).collect::<Vec<_>>(), vec![100, 100, 30]);
        // The 1000-predicate cap per filter is never approached.
        assert!(ids(&b[0]).as_array().unwrap().len() <= 101);
    }

    #[test]
    fn parses_vn_ids_and_urls() {
        assert_eq!(parse_vn_id("v17").as_deref(), Some("v17"));
        assert_eq!(parse_vn_id(" V0042 ").as_deref(), Some("v42"));
        assert_eq!(parse_vn_id("https://vndb.org/v17/chars#main").as_deref(), Some("v17"));
        assert_eq!(parse_vn_id("Fate/stay night"), None);
        assert_eq!(parse_vn_id("r17"), None);
        assert_eq!(parse_vn_id("v"), None);
    }
}

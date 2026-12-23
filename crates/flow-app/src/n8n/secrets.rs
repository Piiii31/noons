//! Keys that people paste into n8n nodes, found and left out.
//!
//! An n8n file is shared and kept in places that a password store is not. Keys
//! normally live in n8n's credentials, which an export names but does not hold;
//! some people still type one into a header or a URL, and those must not travel
//! on into a flow, a prompt, or a report.

use serde_json::{Map, Value};

/// What stands where a value was left out.
pub const GONE: &str = "[removed]";

/// How deep a value may go before the rest is dropped.
const DEEPEST: usize = 24;

const SECRET_NAMES: [&str; 13] = [
    "apikey",
    "token",
    "password",
    "passwd",
    "secret",
    "authorization",
    "bearer",
    "privatekey",
    "accesskey",
    "cookie",
    "signature",
    "pwd",
    "passphrase",
];

/// Names that are a key only when they are the whole name.
const SECRET_WHOLE_NAMES: [&str; 4] = ["key", "auth", "sig", "pass"];

const PREFIXES: [&str; 22] = [
    "sk-",
    "sk_",
    "pk_live",
    "pk_test",
    "rk_live",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "github_pat_",
    "glpat-",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxs-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "whsec_",
    "shpat_",
    "eyJ",
];

/// Whether a field of this name holds a key, a password or a token.
pub fn is_secret_name(name: &str) -> bool {
    let name: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    SECRET_WHOLE_NAMES.contains(&name.as_str()) || SECRET_NAMES.iter().any(|s| name.contains(s))
}

/// Whether text looks like a key whatever field it is in: a `Bearer` header, or
/// the start that well-known services give their keys.
pub fn looks_like_secret(text: &str) -> bool {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let scheme = ["bearer ", "basic ", "token "]
        .iter()
        .any(|s| lower.starts_with(s));
    if scheme && text.len() >= 14 {
        return true;
    }
    !text.contains(' ')
        && (PREFIXES
            .iter()
            .any(|p| text.starts_with(p) && text.len() >= p.len() + 10)
            || (text.starts_with("SG.") && text.len() >= 30))
}

/// The same address without the password in front of the host, and without the
/// value of any query part that is named like a key.
pub fn clean_url(text: &str, removed: &mut usize) -> String {
    let Some((scheme, rest)) = text.split_once("://") else {
        return text.to_string();
    };
    let (front, tail) = match rest.find(['/', '?', '#']) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let front = match front.rsplit_once('@') {
        Some((_, host)) => {
            *removed += 1;
            host
        }
        None => front,
    };
    let (path, query) = match tail.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (tail, None),
    };
    let mut out = format!("{scheme}://{front}{path}");
    if let Some(query) = query {
        let (query, fragment) = match query.split_once('#') {
            Some((query, fragment)) => (query, Some(fragment)),
            None => (query, None),
        };
        let parts: Vec<String> = query
            .split('&')
            .map(|part| match part.split_once('=') {
                Some((name, value)) if is_secret_name(name) && !value.is_empty() => {
                    *removed += 1;
                    format!("{name}={GONE}")
                }
                _ => part.to_string(),
            })
            .collect();
        out.push('?');
        out.push_str(&parts.join("&"));
        if let Some(fragment) = fragment {
            out.push('#');
            out.push_str(fragment);
        }
    }
    out
}

/// A copy of `value` with every key left out, counting them in `removed`.
pub fn clean(value: &Value, removed: &mut usize) -> Value {
    walk(value, None, removed, 0)
}

fn walk(value: &Value, name: Option<&str>, removed: &mut usize, depth: usize) -> Value {
    if depth > DEEPEST {
        return Value::Null;
    }
    match value {
        Value::String(text) => {
            let secret_field = name.is_some_and(is_secret_name);
            if !text.is_empty() && text != GONE && (secret_field || looks_like_secret(text)) {
                *removed += 1;
                Value::String(GONE.into())
            } else {
                // The address may be written after an `=`, as n8n does for expressions.
                let (equals, bare) = match text.strip_prefix('=') {
                    Some(bare) => ("=", bare),
                    None => ("", text.as_str()),
                };
                Value::String(format!("{equals}{}", clean_url(bare, removed)))
            }
        }
        Value::Array(list) => Value::Array(
            list.iter()
                .map(|item| walk(item, name, removed, depth + 1))
                .collect(),
        ),
        Value::Object(map) => {
            // `{ "name": "Authorization", "value": "..." }` is how n8n lists headers.
            let label = ["name", "key"]
                .iter()
                .filter_map(|field| map.get(*field).and_then(Value::as_str))
                .find(|label| is_secret_name(label));
            let mut out = Map::new();
            for (key, inner) in map {
                let inner_name = match (key.as_str(), label) {
                    ("value", Some(label)) => Some(label),
                    // Next to a `value`, `key` is the name of a pair, not a key itself.
                    ("key", _) if map.contains_key("value") => None,
                    _ => Some(key.as_str()),
                };
                out.insert(key.clone(), walk(inner, inner_name, removed, depth + 1));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn names_that_hold_keys() {
        for name in [
            "apiKey",
            "api_key",
            "accessToken",
            "Authorization",
            "client-secret",
            "key",
        ] {
            assert!(is_secret_name(name), "{name}");
        }
        for name in [
            "url",
            "method",
            "sheetName",
            "keyboard",
            "operation",
            "authentication",
        ] {
            assert!(!is_secret_name(name), "{name}");
        }
    }

    #[test]
    fn values_that_look_like_keys() {
        for value in [
            "Bearer abcdef0123456789",
            "sk-live-1234567890abcdef",
            "ghp_abcdefghijklmnop123456",
            "xoxb-123456789012-abcdef",
            "AKIAABCDEFGHIJKLMNOP",
        ] {
            assert!(looks_like_secret(value), "{value}");
        }
        for value in [
            "hello world",
            "https://example.com/a",
            "boss@example.com",
            "sk-",
            "Bearer",
        ] {
            assert!(!looks_like_secret(value), "{value}");
        }
    }

    #[test]
    fn urls_lose_passwords_and_key_parts_only() {
        let mut removed = 0;
        let url = clean_url(
            "https://me:hunter2@api.example.com/v1/items?page=2&api_key=SECRET123&sort=asc#top",
            &mut removed,
        );
        assert_eq!(
            url,
            "https://api.example.com/v1/items?page=2&api_key=[removed]&sort=asc#top"
        );
        assert_eq!(removed, 2);
        assert_eq!(clean_url("not a url", &mut removed), "not a url");
    }

    #[test]
    fn header_pairs_and_named_fields_are_cleaned() {
        let mut removed = 0;
        let value = json!({
            "headerParameters": {"parameters": [{"name": "Authorization", "value": "anything"},
                                               {"name": "Accept", "value": "json"}]},
            "apiKey": "abc",
            "limit": 5
        });
        let cleaned = clean(&value, &mut removed);
        assert_eq!(removed, 2);
        let text = cleaned.to_string();
        assert!(
            !text.contains("anything") && !text.contains("\"abc\""),
            "{text}"
        );
        assert!(text.contains("json") && text.contains('5'), "{text}");
    }
}

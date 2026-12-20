//! Small models often get tool calls a little wrong: arguments with a missing
//! bracket, a trailing comma, or a call written in the answer's own words
//! instead of through the tool interface. This reads what was meant.

use serde_json::Value;

/// The JSON a model meant, when it is close enough to read.
pub fn repair_json(text: &str) -> Option<Value> {
    let text = text.trim();
    if text.is_empty() {
        return Some(Value::Object(Default::default()));
    }
    let text = strip_fence(text);
    if let Ok(value) = serde_json::from_str(text) {
        return Some(value);
    }
    let start = text.find(['{', '['])?;
    let fixed = close(&without_trailing_commas(&text[start..]));
    serde_json::from_str(&fixed).ok()
}

fn strip_fence(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("```") else {
        return text;
    };
    let rest = rest.split_once('\n').map_or(rest, |(_, body)| body);
    rest.rsplit_once("```")
        .map_or(rest, |(body, _)| body)
        .trim()
}

/// Removes a comma that comes right before a closing bracket, outside strings.
fn without_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let (mut in_string, mut escaped) = (false, false);
    for (at, &c) in chars.iter().enumerate() {
        if in_string {
            out.push(c);
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        if c == '"' {
            in_string = true;
        }
        if c == ',' {
            let next = chars[at + 1..].iter().find(|c| !c.is_whitespace());
            if matches!(next, Some('}') | Some(']') | None) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Ends an unfinished string and closes the brackets that are still open. Text
/// after the first complete value is dropped.
fn close(text: &str) -> String {
    let mut stack = Vec::new();
    let (mut in_string, mut escaped) = (false, false);
    let mut end = text.len();
    for (at, c) in text.char_indices() {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => stack.push('}'),
            '[' => stack.push(']'),
            '}' | ']' => {
                stack.pop();
                if stack.is_empty() {
                    end = at + c.len_utf8();
                    break;
                }
            }
            _ => {}
        }
    }
    let mut fixed = text[..end].to_string();
    if in_string {
        fixed.push('"');
    }
    while let Some(closer) = stack.pop() {
        fixed.push(closer);
    }
    fixed
}

/// A call a model wrote in its answer instead of making it.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub name: String,
    pub arguments: Value,
}

/// Finds calls written out as `<tool_call>{...}</tool_call>`, which Hermes-style
/// models do, as `<function=...>` tags, which Qwen's coding models do, as
/// `[TOOL_CALLS][{...}]`, which Mistral's do, or as nothing but the JSON of one
/// call, which Llama's do. Only tools in `known` count. The second part is the
/// answer without those calls.
pub fn written_calls(text: &str, known: &[&str]) -> (Vec<Written>, String) {
    if let Some(call) = whole_call(text, known) {
        return (vec![call], String::new());
    }
    let mut calls = Vec::new();
    let mut rest = String::new();
    let mut left = text;
    while let Some(start) = left.find("<tool_call>") {
        rest.push_str(&left[..start]);
        let body = &left[start + "<tool_call>".len()..];
        let (inside, after) = match body.find("</tool_call>") {
            Some(end) => (&body[..end], &body[end + "</tool_call>".len()..]),
            None => (body, ""),
        };
        calls.extend(call_from(inside, known));
        left = after;
    }
    rest.push_str(left);
    let mut rest = without_tagged(&rest, known, &mut calls);
    if let Some(at) = rest.find("[TOOL_CALLS]") {
        let list = rest[at + "[TOOL_CALLS]".len()..].to_string();
        if let Some(Value::Array(items)) = repair_json(&list) {
            for item in items {
                calls.extend(call_of(&item, known));
            }
            rest.truncate(at);
        }
    }
    (calls, rest.trim().to_string())
}

const FUNCTION: &str = "<function=";

fn call_from(text: &str, known: &[&str]) -> Option<Written> {
    if text.trim_start().starts_with(FUNCTION) {
        return tagged_call(text, known);
    }
    call_of(&repair_json(text)?, known)
}

/// A call that is all the model answered, with nothing around it: it has to be
/// whole and shaped as a call, so that JSON a person asked for is left alone.
fn whole_call(text: &str, known: &[&str]) -> Option<Written> {
    let text = text.trim();
    let text = text.strip_prefix("<|python_tag|>").unwrap_or(text).trim();
    let value: Value = serde_json::from_str(strip_fence(text)).ok()?;
    if value.get("arguments").is_none() && value.get("parameters").is_none() {
        return None;
    }
    call_of(&value, known)
}

/// `<function=Name><parameter=key>value</parameter></function>`.
fn tagged_call(text: &str, known: &[&str]) -> Option<Written> {
    let (name, mut body) = text.trim().strip_prefix(FUNCTION)?.split_once('>')?;
    let name = known_name(name.trim(), known)?;
    let mut arguments = serde_json::Map::new();
    while let Some((_, after)) = body.split_once("<parameter=") {
        let (key, after) = after.split_once('>')?;
        let (value, left) = after.split_once("</parameter>")?;
        // The line breaks beside the tags are how it is laid out, not the value.
        let value = value.strip_prefix('\n').unwrap_or(value);
        let value = value.strip_suffix('\n').unwrap_or(value);
        arguments.insert(key.trim().into(), value.into());
        body = left;
    }
    Some(Written {
        name: name.into(),
        arguments: Value::Object(arguments),
    })
}

/// Takes the tagged calls that stand on their own out of an answer.
fn without_tagged(text: &str, known: &[&str], calls: &mut Vec<Written>) -> String {
    let mut kept = String::new();
    let mut left = text;
    while let Some(start) = left.find(FUNCTION) {
        let end = left[start..]
            .find("</function>")
            .map_or(left.len(), |at| start + at + "</function>".len());
        match tagged_call(&left[start..end], known) {
            Some(call) => {
                kept.push_str(&left[..start]);
                calls.push(call);
            }
            None => kept.push_str(&left[..end]),
        }
        left = &left[end..];
    }
    kept.push_str(left);
    kept
}

/// The tool that was meant: models often write `bash` for `Bash`.
pub(crate) fn known_name<'a>(name: &str, known: &[&'a str]) -> Option<&'a str> {
    let same = known.iter().find(|one| **one == name);
    same.or_else(|| known.iter().find(|one| one.eq_ignore_ascii_case(name)))
        .copied()
}

fn call_of(value: &Value, known: &[&str]) -> Option<Written> {
    let name = known_name(value["name"].as_str()?, known)?;
    let arguments = match (&value["arguments"], &value["parameters"]) {
        (Value::String(text), _) => repair_json(text)?,
        (Value::Null, Value::Null) => Value::Object(Default::default()),
        (Value::Null, other) | (other, _) => other.clone(),
    };
    Some(Written {
        name: name.into(),
        arguments,
    })
}

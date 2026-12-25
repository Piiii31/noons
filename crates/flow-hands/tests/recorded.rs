//! The lines of a model, read the way the Python original read them. `recorded.jsonl` holds its own
//! answers: the shortest one for each kind of line, and for each reason to refuse one. Only the
//! name in one message is Noon's.

use flow_hands::commands::{LineParser, Parsed};
use flow_hands::elements::parse_table;
use serde_json::Value;

#[test]
fn lines_are_read_as_the_original_read_them() {
    let cases = include_str!("recorded.jsonl");
    for case in cases.lines() {
        let case: Value = serde_json::from_str(case).unwrap();
        let args = &case["args"];
        let table = args[4].as_object().map(|table| parse_table(table).unwrap());
        // Recorded on Windows.
        let space = args[3].as_str().unwrap();
        let mut parser =
            LineParser::new(args[1].as_i64(), args[2].as_i64(), space, table, true).unwrap();
        let chunks = args[0].as_array().unwrap();
        let mut read: Vec<Parsed> = chunks
            .iter()
            .flat_map(|chunk| parser.feed(chunk.as_str().unwrap()))
            .collect();
        read.extend(parser.flush());
        let read: Vec<Value> = read.iter().map(Parsed::to_json).collect();
        assert_eq!(Value::Array(read), case["lines"], "{args}");
    }
}

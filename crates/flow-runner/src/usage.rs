//! How much of its limits an account has used, as the program that is signed in to it says.

use serde::Serialize;
use serde_json::Value;

/// One limit of an account.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Allowance {
    /// How long it counts, in minutes: 5 hours, or a week.
    pub minutes: u64,
    /// How much of it is used, in percent.
    pub used: f64,
    /// When it starts anew, in Unix seconds.
    pub resets_at: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// Empty when the program does not say.
    pub limits: Vec<Allowance>,
    /// Set when the account does not answer now: when it does again, or 0 when nobody says.
    pub full_until: Option<u64>,
}

impl Usage {
    /// `answers` is whether the account still does, when that is known apart from its limits:
    /// one at 100 % can have a little left, or go on for money.
    pub fn new(limits: Vec<Allowance>, answers: Option<bool>) -> Self {
        let full = limits.iter().filter(|one| one.used >= 100.0);
        let until = full.map(|one| one.resets_at.unwrap_or(0)).max();
        Self {
            limits,
            full_until: match answers {
                Some(true) => None,
                Some(false) => until.or(Some(0)),
                None => until,
            },
        }
    }
}

/// What Claude Code answers `/usage` with, if this line is that. Nothing is in it for an account
/// that pays by use, and when nobody is signed in.
pub(crate) fn of_claude(line: &str) -> Option<Usage> {
    let line: Value = serde_json::from_str(line).ok()?;
    let said = &line["usage_report"]["rate_limits"];
    let Some(limits) = said["limits"].as_array() else {
        return (line["type"] == "result").then(Usage::default);
    };
    let limits = limits.iter().filter_map(|one| {
        Some(Allowance {
            minutes: match one["kind"].as_str()? {
                "session" => 5 * 60,
                "weekly_all" => 7 * 24 * 60,
                // Of one family of models, which says nothing of the others.
                _ => return None,
            },
            used: one["percent"].as_f64()?,
            resets_at: one["resets_at"].as_str().and_then(seconds),
        })
    });
    let more = &said["extra_usage"];
    let goes_on = more["is_enabled"] == true && more["utilization"].as_f64().unwrap_or(0.0) < 100.0;
    Some(Usage::new(limits.collect(), goes_on.then_some(true)))
}

/// `2026-12-23T18:10:00+00:00` in Unix seconds. Claude Code says its times in UTC.
fn seconds(at: &str) -> Option<u64> {
    let at = at.strip_suffix("+00:00").or(at.strip_suffix('Z'))?;
    let parts: Vec<u64> = at
        .split(['-', 'T', ':', '.'])
        .map_while(|part| part.parse().ok())
        .collect();
    let [year, month @ 1..=12, day @ 1..=31, hour, minute, second, ..] = parts[..] else {
        return None;
    };
    // A year that begins in March has its odd day last.
    let (year, month) = match month {
        1 | 2 => (year.checked_sub(1)?, month + 9),
        _ => (year, month - 3),
    };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    Some(days.checked_sub(719_468)? * 86_400 + hour * 3600 + minute * 60 + second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_read_as_claude_code_writes_it() {
        for (said, at) in [
            ("2026-12-23T18:10:00+00:00", Some(1_798_049_400)),
            ("2028-02-29T00:00:01Z", Some(1_835_395_201)),
            ("2027-01-01T00:00:00.123456+00:00", Some(1_798_761_600)),
            ("1970-01-01T00:00:00Z", Some(0)),
            // Another zone would be read wrongly, so it is not read.
            ("2026-12-23T18:10:00+02:00", None),
            ("tomorrow", None),
            ("", None),
        ] {
            assert_eq!(seconds(said), at, "{said}");
        }
    }

    #[test]
    fn an_account_that_goes_on_for_money_is_not_full() {
        let said = |extra: &str| {
            let line = format!(
                r#"{{"type":"assistant","usage_report":{{"rate_limits":{{"limits":[
                {{"kind":"session","percent":100,"resets_at":"1970-01-01T00:01:00Z"}}]{extra}}}}}}}"#
            );
            of_claude(&line).unwrap().full_until
        };
        assert_eq!(said(""), Some(60));
        assert_eq!(said(r#","extra_usage":{"is_enabled":false}"#), Some(60));
        let on = r#","extra_usage":{"is_enabled":true,"utilization":null}"#;
        assert_eq!(said(on), None);
        let spent = r#","extra_usage":{"is_enabled":true,"utilization":100}"#;
        assert_eq!(said(spent), Some(60));
    }

    #[test]
    fn an_account_without_limits_says_nothing() {
        let line = r#"{"type":"assistant","message":{},"usage_report":null}"#;
        assert_eq!(of_claude(line), None);
        let end = r#"{"type":"result","is_error":false}"#;
        assert_eq!(of_claude(end), Some(Usage::default()));
    }
}

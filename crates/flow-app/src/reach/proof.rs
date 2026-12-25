//! Whether the numbers, dates and names of an answer stand in the pages that were read for it. It
//! says where a fact comes from, not that it is right. No model takes part.

use std::collections::{BTreeSet, HashSet};

use regex::Regex;
use serde::Serialize;

/// A number, and what makes a big one of it.
const NUMBER: &str = r"(\d{1,3}(?:[ \u{a0}\u{202f}]\d{3})+|\d+(?:[.,'’]\d+)*)(?:\s?(thousand|mille|tausend|mil|million\w*|millón|milhões|mio|milliard\w*|billion\w*|mrd)\b)?";
/// Days, first those with a month in words, before or after it.
const DAYS: [&str; 4] = [
    r"\b(?P<d>\d{1,2})(?:st|nd|rd|th|er|\.)?\s+(?:of\s+|de\s+|d['’])?(?P<name>\p{L}+)\b\.?,?(?:\s+(?:de\s+)?(?P<y>\d{4})\b)?",
    r"\b(?P<name>\p{L}+)\.?\s+(?P<d>\d{1,2})(?:st|nd|rd|th)?\b(?:,?\s+(?P<y>\d{4})\b)?",
    r"\b(?P<y>\d{4})-(?P<m>\d{2})-(?P<d>\d{2})\b",
    r"\b(?P<d>\d{1,2})[/.](?P<m>\d{1,2})[/.](?P<y>\d{4})\b",
];
/// In English, French, German, Spanish, Italian and Portuguese.
const MONTHS: [&str; 12] = [
    "january jan janvier janv januar enero ene gennaio gen janeiro",
    "february feb fevrier fevr februar febrero febbraio fevereiro fev",
    "march mar mars marz marzo marco",
    "april apr avril avr abril abr aprile",
    "may mai mayo maggio maio",
    "june jun juin juni junio giugno junho",
    "july jul juillet juil juli julio luglio julho",
    "august aug aout agosto ago",
    "september sep sept septembre septiembre settembre setembro",
    "october oct octobre oktober okt octubre ottobre outubro",
    "november nov novembre noviembre novembro",
    "december dec decembre dezember dez diciembre dicembre dezembro",
];
/// Two words or more that begin with a capital letter: a single one may only begin a sentence.
const NAME: &str = r"\p{Lu}[\p{L}\p{M}'’-]+(?: (?:(?:de|la|le|du|des|von|van|of|del|der|di|da) )?\p{Lu}[\p{L}\p{M}'’-]+)+";
/// Code, addresses, the numbers of pages and of rows, headings, the names of columns, and the line
/// Noon writes into its copy itself.
const ASIDE: &str = r"(?m)```[\s\S]*?(?:```|\z)|`[^`\n]*`|https?://[^\s)>]+|\[\d+(?:, ?\d+)*\]|^\s*\d+[.)]\s|^#.*$|^.*\|.*\n[ |:-]*---[ |:-]*$|^Read \d{4}-\S+Z with .*$";

/// What came of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Proof {
    /// How many facts were looked for, and in how many pages.
    pub facts: usize,
    pub pages: usize,
    /// Those that stand in none of them, as the answer writes them.
    pub missing: Vec<String>,
}

/// Holds an answer against the pages. What the person wrote themself needs no proof.
pub(super) fn proved(answer: &str, asked: &str, pages: &[String]) -> Proof {
    let looks = Looks::new();
    let asked = looks.at(asked);
    let read: Vec<Said> = pages.iter().map(|page| looks.at(page)).collect();
    let mut proof = Proof {
        pages: pages.len(),
        ..Proof::default()
    };
    let mut seen = BTreeSet::new();
    let mut fact = |written: &str, there: bool| {
        let written = written.trim().to_string();
        if seen.insert(written.clone()) {
            proof.facts += 1;
            proof.missing.extend((!there).then_some(written));
        }
    };

    let text = looks.aside.replace_all(answer, "\n").into_owned();
    let (days, rest) = looks.days(&text);
    for (written, days) in days {
        if !asked.has_day(&days) {
            fact(&written, read.iter().any(|page| page.has_day(&days)));
        }
    }
    for found in looks.number.captures_iter(&rest) {
        let all = found.get(0).expect("it was found");
        let values = values(&found);
        let sign = rest[..all.start()].chars().next_back();
        let sign = sign.filter(|sign| "$€£".contains(*sign)).map(String::from);
        let unit = rest[all.end()..].trim_start().chars().next();
        let unit = unit.filter(|unit| "%$€£".contains(*unit)).map(String::from);
        let small = values.iter().all(|one| one.len() == 1) && sign.is_none() && unit.is_none();
        if !small && asked.numbers.is_disjoint(&values) {
            let there = read.iter().any(|page| !page.numbers.is_disjoint(&values));
            let written = [
                sign.unwrap_or_default(),
                all.as_str().into(),
                unit.unwrap_or_default(),
            ];
            fact(&written.concat(), there);
        }
    }
    for found in looks.name.find_iter(&rest) {
        let words = |text: &str| -> Vec<String> {
            let all = words(text).into_iter();
            all.filter(|word| !asked.words.contains(word) && month(word).is_none())
                .collect()
        };
        let on_one = |words: &[String]| {
            let holds = |page: &Said| words.iter().all(|word| page.words.contains(word));
            read.iter().any(holds)
        };
        let all = words(found.as_str());
        let before = rest[..found.start()].trim_end_matches([' ', '*', '_']);
        let begins = !before.ends_with(|c: char| c.is_alphanumeric() || ",(\"'’".contains(c));
        // The first word of a sentence may be no part of the name.
        let after = found
            .as_str()
            .split_once(' ')
            .map_or("", |(_, after)| after);
        let there = on_one(&all) || (begins && on_one(&words(after)));
        if !all.is_empty() {
            fact(found.as_str(), there);
        }
    }
    proof
}

/// What a text says, in the one way it is compared.
struct Said {
    numbers: HashSet<String>,
    days: HashSet<Day>,
    words: HashSet<String>,
}

/// Month, day, and the year where it is said.
type Day = (u32, u32, Option<String>);

impl Said {
    /// A day without its year is the same one, whichever of the two leaves it out.
    fn has_day(&self, days: &[Day]) -> bool {
        let same = |a: &Day, b: &Day| {
            (a.0, a.1) == (b.0, b.1) && (a.2 == b.2 || a.2.is_none() || b.2.is_none())
        };
        days.iter().any(|a| self.days.iter().any(|b| same(a, b)))
    }
}

struct Looks {
    aside: Regex,
    number: Regex,
    name: Regex,
    days: [Regex; 4],
}

impl Looks {
    fn new() -> Self {
        let regex = |text: &str| Regex::new(text).expect("it is written here");
        Looks {
            aside: regex(ASIDE),
            number: regex(&format!("(?i){NUMBER}")),
            name: regex(NAME),
            days: DAYS.map(|one| regex(&format!("(?i){one}"))),
        }
    }

    fn at(&self, text: &str) -> Said {
        let text = self.aside.replace_all(text, "\n");
        let days = self.days(&text).0.into_iter().flat_map(|(_, days)| days);
        let mut numbers = HashSet::new();
        for found in self.number.captures_iter(&text) {
            numbers.extend(values(&found));
            // Beside what it is with "million", as it stands. And "4 100" may be two numbers.
            numbers.extend(readings(&found[1]));
            numbers.extend(
                found[1]
                    .split([' ', '\u{a0}', '\u{202f}'])
                    .flat_map(readings),
            );
        }
        Said {
            numbers,
            days: days.collect(),
            words: words(&text).into_iter().collect(),
        }
    }

    /// The days a text names, as it writes them, and the text without them.
    fn days(&self, text: &str) -> (Vec<(String, Vec<Day>)>, String) {
        let (mut all, mut rest) = (Vec::new(), text.to_string());
        for look in &self.days {
            let mut left = String::new();
            let mut at = 0;
            for found in look.captures_iter(&rest) {
                let of = |name: &str| found.name(name).map(|one| one.as_str());
                let number = |name: &str| of(name).and_then(|one| one.parse::<u32>().ok());
                let day = number("d").unwrap_or_default();
                let month = number("m")
                    .or_else(|| month(of("name")?))
                    .unwrap_or_default();
                // "05/06" is a day of June or of May.
                let either = [(month, day), (day, month)];
                let either = &either[..if of("m").is_some() && day <= 12 { 2 } else { 1 }];
                let year = of("y").map(String::from);
                let is = |(m, d): &&(u32, u32)| (1..=12).contains(m) && (1..=31).contains(d);
                let days = either
                    .iter()
                    .filter(is)
                    .map(|(m, d)| (*m, *d, year.clone()));
                let days: Vec<Day> = days.collect();
                let whole = found.get(0).expect("it was found");
                if !days.is_empty() {
                    all.push((whole.as_str().to_string(), days));
                    left.push_str(&rest[at..whole.start()]);
                    left.push('\n');
                    at = whole.end();
                }
            }
            left.push_str(&rest[at..]);
            rest = left;
        }
        (all, rest)
    }
}

fn month(name: &str) -> Option<u32> {
    let name = folded(name);
    let at = MONTHS
        .iter()
        .position(|names| names.split(' ').any(|one| one == name))?;
    Some(at as u32 + 1)
}

/// The words of a text that can tell one name from another.
fn words(text: &str) -> Vec<String> {
    folded(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() > 2)
        .map(String::from)
        .collect()
}

/// In small letters and without accents.
// shortcut: only the accents of western Europe, more when a name of elsewhere is called missing.
fn folded(text: &str) -> String {
    let plain = |c: char| match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => c,
    };
    text.to_lowercase().chars().map(plain).collect()
}

/// What a found number may stand for, with the "million" after it.
fn values(found: &regex::Captures) -> HashSet<String> {
    let much = found
        .get(2)
        .map_or(String::new(), |one| folded(one.as_str()));
    let zeros = match &*much {
        "" => 0,
        "thousand" | "mille" | "tausend" | "mil" => 3,
        "mrd" => 9,
        big if big.starts_with("milliard") || big.starts_with("billion") => 9,
        _ => 6,
    };
    let bigger = |one: String| {
        let (whole, part) = one.split_once('.').unwrap_or((&one, ""));
        let part = format!("{part:0<zeros$}");
        trimmed(&format!("{whole}{}", &part[..zeros]), &part[zeros..])
    };
    readings(&found[1]).into_iter().map(bigger).collect()
}

/// What the signs of a number may mean: "1,055" is a thousand and more, or a little over one.
fn readings(number: &str) -> Vec<String> {
    // Arabic and Persian digits count as ours.
    let ours = |c: char| match u32::from(c) {
        n @ 0x660..=0x669 => char::from_digit(n - 0x660, 10).unwrap_or(c),
        n @ 0x6f0..=0x6f9 => char::from_digit(n - 0x6f0, 10).unwrap_or(c),
        _ => c,
    };
    let number: String = number.chars().map(ours).collect();
    let parts: Vec<&str> = number.split(|c: char| !c.is_numeric()).collect();
    let (last, first) = parts.split_last().expect("a split gives one part");
    if first.is_empty() {
        return vec![trimmed(last, "")];
    }
    let grouped = parts[1..].iter().all(|part| part.len() == 3);
    let spaced = number.contains([' ', '\u{a0}', '\u{202f}', '\'', '’']);
    let whole = grouped.then(|| trimmed(&parts.concat(), ""));
    let broken =
        first[1..].iter().all(|part| part.len() == 3) && !(grouped && (spaced || first.len() > 1));
    let broken = broken.then(|| trimmed(&first.concat(), last));
    let all: Vec<String> = whole.into_iter().chain(broken).collect();
    match all.is_empty() {
        // The number of a version, or an hour.
        true => vec![number],
        false => all,
    }
}

fn trimmed(whole: &str, part: &str) -> String {
    let (whole, part) = (whole.trim_start_matches('0'), part.trim_end_matches('0'));
    let whole = if whole.is_empty() { "0" } else { whole };
    match part {
        "" => whole.into(),
        _ => format!("{whole}.{part}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "Eiffel Tower\nhttps://a.example/2077\nRead 2026-12-25T01:00:00Z with Noon\n\n\
        The tower is 330 metres (1,083 ft) tall and weighs 10 100 tonnes. It opened on 31 March 1889, \
        and Gustave Eiffel's company built it. It cost 7.8 million francs. Kylian Mbappé went up in 15,75 seconds.";

    fn against(answer: &str) -> (usize, Vec<String>) {
        let proof = proved(
            answer,
            "What did Jane Doe pay for 77 tickets?",
            &[PAGE.into()],
        );
        (proof.facts, proof.missing)
    }

    fn all_there(answer: &str, facts: usize) {
        assert_eq!(against(answer), (facts, vec![]), "{answer}");
    }

    #[test]
    fn a_fact_written_another_way_is_the_same() {
        all_there("It is 330 m or 1 083 ft (1.083 ft, 1083 ft) tall.", 4);
        all_there("It weighs 10,100 t, 10.100 t or 10\u{202f}100 t.", 3);
        all_there("15.75 s and 15,750 s", 2);
        all_there("7,800,000 francs, or 7,8 millions", 2);
        all_there(
            "Opened March 31, 1889. Le 31 mars 1889. 1889-03-31, 31/03/1889 and 31 March.",
            5,
        );
        all_there("Kylian Mbappe came after **Gustave Eiffel**.", 2);
    }

    #[test]
    fn what_no_page_says_is_named_as_it_is_written() {
        let answer =
            "It is 324 m tall, opened on 30 March 1889 and costs €35.30. Built by Jane Smith.";
        assert_eq!(
            against(answer),
            (
                4,
                vec![
                    "30 March 1889".into(),
                    "324".into(),
                    "€35.30".into(),
                    "Jane Smith".into()
                ]
            )
        );
        // Neither its address nor the hour it was read is what a page says.
        assert_eq!(against("2077 or 2026").1, ["2077", "2026"]);
    }

    #[test]
    fn what_is_no_fact_of_the_answer_is_left_out() {
        all_there("# The Whole Truth\n1. See [1], [12, 14] and https://b.example/999\n12. `row[555]`\n```\n888\n```", 0);
        // Small counts are the answer's own words, and the rest is what the person wrote.
        all_there("Here are 3 ways for Jane Doe with 77 tickets.", 0);
        // A sentence begins with a capital letter.
        all_there("However Gustave built it. In October he rested.", 1);
        assert_eq!(
            proved("It is 330 m.", "", &[]),
            Proof {
                facts: 1,
                pages: 0,
                missing: vec!["330".into()]
            }
        );
    }
}

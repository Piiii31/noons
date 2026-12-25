//! The words in the picture of a window, for what an app only paints and tells nobody of. This
//! computer reads them by itself where it can (see `Desk::words`), so a model that sees no pictures
//! can use them too. A press on them is a click at their place.

use super::*;

/// Some letters that stand together, and where in the picture: left, top, right and bottom.
pub type Word = (String, [usize; 4]);

/// What they are called in what a model is shown. Nothing else has this role.
pub(in crate::reach) const WORDS: &str = "words";
/// A picture that fills much of a window and can be pressed. Newer browsers call it by all that is
/// painted in it, such as the menu of a game, so only its whole name means the picture itself.
pub(in crate::reach) const CANVAS: &str = "canvas";
/// These show or hold something else than the words they are called by.
const HOLD: [&str; 13] = [
    CANVAS, "document", "generic", "img", "list", "menu", "menubar", "status", "table", "tablist",
    "toolbar", "tree", "window",
];
/// How far above a button the question may stand that it answers, in heights of its letters.
const ABOVE: i32 = 12;

/// The letters and numbers of a text, with one sign for those that look alike in a picture.
pub(in crate::reach) fn alike(text: &str) -> String {
    let small = text.to_lowercase();
    let signs = small.chars().map(|sign| match sign {
        '0' => 'o',
        '1' | 'i' | '|' => 'l',
        '5' => 's',
        '8' => 'b',
        sign => sign,
    });
    let signs: String = signs.filter(|sign| sign.is_alphanumeric()).collect();
    signs.replace("rn", "m").replace("vv", "w")
}

/// The pictures that are read for the words in one, in grey and so many times as large: with dark
/// words on white, as it is, and with black words on white. Each finds words that the others miss,
/// such as those on a coloured button beside plain ones, or one that stands alone.
#[cfg(any(windows, test))]
pub(in crate::reach) fn to_read(shot: &Shot, by: usize) -> [Vec<u8>; 3] {
    let grey = |dot: &[u8; 4]| {
        let [red, green, blue, _] = dot.map(u32::from);
        ((77 * red + 150 * green + 29 * blue) >> 8) as u8
    };
    let wide = shot.size.0;
    let plain: Vec<u8> = shot.pixels.as_chunks::<4>().0.iter().map(grey).collect();
    let even = even(&plain, wide);
    let black = black(&even, wide);
    [even, plain, black].map(|dots| larger(&dots, wide, by))
}

/// Of each dot and all within `far` of it, the one that `pick` takes.
#[cfg(any(windows, test))]
fn near(dots: &[u8], wide: usize, far: usize, pick: impl Fn(u8, u8) -> u8) -> Vec<u8> {
    let mut all = dots.to_vec();
    // Across in each row, and then down.
    for (row, step) in [(wide, 1), (dots.len(), wide)] {
        let dots = all.clone();
        for (to, from) in all.chunks_mut(row).zip(dots.chunks(row)) {
            for far in (1..=far).map(|far| (far * step).min(row)) {
                let after = to[far..].iter_mut().zip(from);
                after.for_each(|(to, from)| *to = pick(*to, *from));
                let before = to.iter_mut().zip(&from[far..]);
                before.for_each(|(to, from)| *to = pick(*to, *from));
            }
        }
    }
    all
}

/// Dark words on white, whatever colours they have: each dot as far from white as it was from what
/// is behind it.
#[cfg(any(windows, test))]
fn even(dots: &[u8], wide: usize) -> Vec<u8> {
    // No line of a letter is wider than twice this and one.
    let least = |dots: &[u8]| near(dots, wide, 3, u8::min);
    let most = |dots: &[u8]| near(dots, wide, 3, u8::max);
    // The picture without its light lines, and without its dark ones. Where that makes no
    // difference there is no letter, but what stands behind the next one.
    let (dark, light) = (most(&least(dots)), least(&most(dots)));
    let mut behind = 0;
    let without = dark.iter().zip(&light);
    let dots = dots.iter().zip(without).map(|(dot, (dark, light))| {
        if light - dark <= 12 {
            behind = *dot;
        }
        255 - dot.abs_diff(behind)
    });
    dots.collect()
}

/// The same with each word as dark as it can be. What can hardly be seen stays as it is.
#[cfg(any(windows, test))]
fn black(even: &[u8], wide: usize) -> Vec<u8> {
    let darkest = near(even, wide, 16, u8::min);
    let dots = even.iter().zip(darkest).map(|(dot, darkest)| {
        let [dark, most] = [*dot, darkest].map(|dot| u32::from(255 - dot));
        match most {
            40.. => 255 - (dark * 255 / most) as u8,
            _ => *dot,
        }
    });
    dots.collect()
}

/// So many times as large. A new dot lies between four others.
#[cfg(any(windows, test))]
fn larger(dots: &[u8], wide: usize, by: usize) -> Vec<u8> {
    let steps = 0..by as u16;
    let between = |one: u16, next: u16, far: u16| one * (steps.end - far) + next * far;
    // First each row, and then those between two of them.
    let long = |row: &[u8]| -> Vec<u16> {
        let next = row[1..].iter().chain(row.last());
        let pairs = row.iter().zip(next);
        let pairs = pairs.map(|(one, next)| (u16::from(*one), u16::from(*next)));
        pairs
            .flat_map(|(one, next)| steps.clone().map(move |far| (one, next, far)))
            .map(|(one, next, far)| between(one, next, far))
            .collect()
    };
    let rows: Vec<Vec<u16>> = dots.chunks(wide).map(long).collect();
    let mut large = Vec::with_capacity(by * by * dots.len());
    for (one, next) in rows.iter().zip(rows[1..].iter().chain(rows.last())) {
        for far in steps.clone() {
            let row = one.iter().zip(next);
            let row = row.map(|(one, next)| between(*one, *next, far) / (steps.end * steps.end));
            large.extend(row.map(|dot| dot as u8));
        }
    }
    large
}

/// The words of one reading, and those of another one where the first has none.
#[cfg(any(windows, test))]
pub(in crate::reach) fn together(
    mut first: Vec<Vec<Word>>,
    other: Vec<Vec<Word>>,
) -> Vec<Vec<Word>> {
    let had: Vec<[usize; 4]> = first.iter().flatten().map(|(_, at)| *at).collect();
    let apart = |one: &[usize; 4], at: &[usize; 4]| {
        (0..2).any(|side| one[side].max(at[side]) >= one[side + 2].min(at[side + 2]))
    };
    for mut line in other {
        line.retain(|(_, at)| had.iter().all(|one| apart(one, at)));
        if !line.is_empty() {
            first.push(line);
        }
    }
    first
}

/// Whether the app tells of these words itself, at this place.
fn told_of(told: &[Thing], words: &str, at: (i32, i32)) -> bool {
    let says = |one: &Thing| [&one.name, &one.value].map(|text| alike(text));
    let its = |one: &Thing| says(one).iter().any(|text| !text.is_empty());
    under(told, at, |_| true).is_some_and(|one| its(one) && !HOLD.contains(&&*one.role))
        || under(told, at, |one| {
            one.role != CANVAS && says(one).iter().any(|text| text.contains(words))
        })
        .is_some()
}

/// The words of a picture that the app tells nothing of, as things that can be used. Only those in
/// this part of the screen.
pub(super) fn painted(
    shot: &Shot,
    lines: Vec<Vec<Word>>,
    part: [i32; 4],
    told: &[Thing],
) -> Vec<Thing> {
    let mut all: Vec<Thing> = Vec::new();
    for line in lines {
        // Words that are further apart than they are high belong to different things.
        let high = line.iter().map(|(_, at)| at[3] - at[1]).max();
        let mut pieces: Vec<Word> = Vec::new();
        for (text, at) in line {
            match pieces.last_mut() {
                Some((words, its)) if Some(at[0].saturating_sub(its[2])) <= high => {
                    words.push(' ');
                    words.push_str(&text);
                    *its = [
                        its[0].min(at[0]),
                        its[1].min(at[1]),
                        at[2],
                        its[3].max(at[3]),
                    ];
                }
                _ => pieces.push((text, at)),
            }
        }
        all.extend(pieces.into_iter().map(|(name, at)| Thing {
            role: WORDS.into(),
            name,
            area: shot.area_of(at),
            usable: shot.clicks,
            ..Thing::default()
        }));
    }
    // Beside what can be used a sign alone is a little picture more often than a word.
    let least = match told.iter().any(Thing::works) {
        true => 2,
        false => 1,
    };
    all.retain(|one| {
        let (words, at) = (alike(&one.name), one.at());
        let [left, top, right, bottom] = part;
        words.chars().count() >= least
            && (left..right).contains(&at.0)
            && (top..bottom).contains(&at.1)
            && !told_of(told, &words, at)
            && under(told, at, Thing::personal).is_none()
    });

    all.sort_by_key(|one| one.area[1]);
    let mut rows: Vec<Vec<Thing>> = Vec::new();
    for one in all {
        match rows.last_mut() {
            Some(row) if one.at().1 < row[0].area[3] => row.push(one),
            _ => rows.push(vec![one]),
        }
    }
    let (mut things, mut often) = (Vec::new(), BTreeMap::new());
    for mut row in rows {
        row.sort_by_key(|one| one.area[0]);
        let names: Vec<&str> = row.iter().map(|one| one.name.as_str()).collect();
        // They are known by what stands beside them too: a Delete may be in each row.
        let beside = names.join(" ");
        let mut key = |name: &str| {
            let key = format!("{WORDS} {beside}|{name}");
            let number = often.entry(key.clone()).or_insert(0);
            *number += 1;
            format!("{key}|{number}")
        };
        let deep = usize::from(row.len() > 1);
        if deep > 0 {
            things.push(Thing {
                key: key(""),
                role: "generic".into(),
                ..Thing::default()
            });
        }
        things.extend(row.into_iter().map(|one| Thing {
            deep,
            key: key(&one.name),
            ..one
        }));
    }
    things
}

/// What stands a little above some words: the question that a painted Yes agrees to.
pub(super) fn above(things: &[Thing], words: &Thing) -> String {
    let [_, top, _, bottom] = words.area;
    let near = top - ABOVE * (bottom - top)..top;
    let its = things
        .iter()
        .filter(|one| one.role == WORDS && near.contains(&one.at().1));
    let its: Vec<&str> = its.map(|one| one.name.as_str()).collect();
    its.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of which each pixel shows two points of the screen, beginning at 100, 50.
    fn shot() -> Shot {
        Shot {
            pixels: Vec::new(),
            size: (400, 300),
            area: [100, 50, 900, 650],
            clicks: true,
        }
    }

    /// How wide a picture of `rows` is.
    const WIDE: usize = 70;

    /// A picture of 12 rows that are all the same.
    fn rows(row: impl Fn(usize) -> u8) -> Shot {
        let dots = (0..WIDE).flat_map(|x| [row(x), row(x), row(x), 0]);
        Shot {
            pixels: dots.collect::<Vec<_>>().repeat(12),
            size: (WIDE, 12),
            ..shot()
        }
    }

    /// A line of words that are 10 high, each beginning at such a place.
    fn line(top: usize, words: &[(&str, usize)]) -> Vec<Word> {
        let one = |(text, left): &(&str, usize)| {
            let wide = 6 * text.chars().count();
            (text.to_string(), [*left, top, left + wide, top + 10])
        };
        words.iter().map(one).collect()
    }

    fn told(role: &str, name: &str, area: [i32; 4]) -> Thing {
        Thing {
            key: format!("{role} {name}"),
            role: role.into(),
            name: name.into(),
            usable: role == "button",
            area,
            ..Thing::default()
        }
    }

    fn all(lines: Vec<Vec<Word>>, told: &[Thing]) -> Vec<Thing> {
        painted(&shot(), lines, [100, 50, 900, 650], told)
    }

    fn names(things: &[Thing]) -> Vec<&str> {
        let words = things.iter().filter(|one| one.role == WORDS);
        words.map(|one| one.name.as_str()).collect()
    }

    #[test]
    fn a_picture_is_read_in_grey_and_larger() {
        let dots = [
            [255, 255, 255, 0],
            [0, 0, 0, 0],
            [255, 0, 0, 0],
            [0, 255, 0, 0],
        ];
        let shot = Shot {
            pixels: dots.concat(),
            size: (2, 2),
            ..shot()
        };
        // Green looks brighter than red.
        assert_eq!(to_read(&shot, 1)[1], [255, 0, 76, 149]);
        // What is between two dots is between their greys, and a dot stays where it was.
        let twice = &to_read(&shot, 2)[1];
        assert_eq!(twice[..8], [255, 127, 0, 0, 165, 120, 74, 74]);
        assert_eq!(twice[8..], [76, 112, 149, 149, 76, 112, 149, 149]);
    }

    #[test]
    fn words_are_dark_on_white_whatever_their_colours_are() {
        // A light line on a dark window, then a box in it with a light and a dark line, and behind
        // it a thick line and a weak one.
        let row = |x: usize| match x {
            8 | 44..50 => 200,
            22 => 230,
            26 => 10,
            16..30 => 120,
            65 => 110,
            _ => 20,
        };
        let [even, plain, black] = to_read(&rows(row), 1);
        let mut seen = [255; WIDE];
        // Each as dark as it differs from what is behind it. The edge of the box is no line.
        (seen[8], seen[22], seen[26], seen[65]) = (75, 145, 145, 165);
        seen[44..50].fill(75);
        assert_eq!(even, seen.repeat(12));
        assert_eq!(plain[..WIDE], (0..WIDE).map(row).collect::<Vec<_>>());
        // And black, each by the darkest near it.
        (seen[8], seen[22], seen[26], seen[65]) = (0, 100, 0, 128);
        seen[44..50].fill(0);
        assert_eq!(black, seen.repeat(12));
    }

    #[test]
    fn what_changes_slowly_is_behind_the_words() {
        let [even, ..] = to_read(&rows(|x| 90 + x as u8), 1);
        assert_eq!(even, [255; 12 * WIDE]);
    }

    #[test]
    fn what_can_hardly_be_seen_is_not_made_black() {
        let [even, _, black] = to_read(&rows(|x| if x == 20 { 70 } else { 50 }), 1);
        assert_eq!((even[20], &black), (235, &even));
    }

    #[test]
    fn what_one_reading_misses_the_other_one_adds() {
        let first = vec![line(20, &[("Louder", 200)])];
        let second = vec![
            line(22, &[("Sound", 20), ("volume", 60), ("L0uder", 198)]),
            line(60, &[("Back", 20)]),
        ];
        let both = [
            line(20, &[("Louder", 200)]),
            line(22, &[("Sound", 20), ("volume", 60)]),
            line(60, &[("Back", 20)]),
        ];
        assert_eq!(together(first, second), both);
    }

    #[test]
    fn words_far_apart_are_several_things_and_stand_as_one_reads_them() {
        let lines = vec![
            line(100, &[("Quit", 20)]),
            // The menu and what is beside it, with a gap as wide as a letter is high and more.
            line(
                20,
                &[("New", 20), ("game", 41), ("Load", 80), ("Help", 120)],
            ),
            // A little lower, and in the same row.
            line(23, &[("v1.2", 300)]),
            line(60, &[("---", 20)]),
        ];
        let things = all(lines, &[]);
        assert_eq!(names(&things), ["New game", "Load", "Help", "v1.2", "Quit"]);
        let one = things.iter().find(|one| one.name == "New game").unwrap();
        assert_eq!((one.area, one.usable), ([140, 90, 230, 110], true));
        // What stands beside it tells it from another one.
        let (_, controls) = in_words(&things, &mut BTreeMap::new(), false);
        let near = |name: &str| {
            let one = controls.iter().find(|one| one.name == name).unwrap();
            one.near.clone()
        };
        assert_eq!(near("Load"), "New game Help v1.2");
        assert_eq!(near("Quit"), "");
    }

    #[test]
    fn what_the_app_tells_of_is_not_given_twice() {
        let lines = || {
            vec![
                line(20, &[("Save", 20), ("Merge", 100), ("x", 200)]),
                line(60, &[("Chart", 20), ("of", 56), ("rain", 74)]),
            ]
        };
        let told_ones = [
            told("document", "Rain", [100, 50, 900, 650]),
            told("button", "Save", [130, 80, 220, 120]),
            told("img", "A picture", [100, 150, 900, 650]),
        ];
        // A sign alone is a little picture more often than a word.
        assert_eq!(names(&all(lines(), &told_ones)), ["Merge", "Chart of rain"]);
        // What says the same there is enough, whatever it is.
        let named = told("img", "chart of rain in May", [100, 150, 900, 650]);
        assert_eq!(names(&all(lines(), &[named])), ["Save", "Merge", "x"]);
        // But a picture to press is called by all that is painted in it, wherever that is.
        let canvas = told("canvas", "Save Merge x Chart of rain", [100, 50, 900, 650]);
        let each = ["Save", "Merge", "x", "Chart of rain"];
        assert_eq!(names(&all(lines(), &[canvas])), each);
        // Where nothing else can be used each sign counts, as on the keys of a calculator.
        let seven = vec![line(20, &[("7", 20), ("8", 60)])];
        assert_eq!(names(&all(seven, &[])), ["7", "8"]);
        // What only the person types is nobody's to read.
        let pin = Thing {
            secret: true,
            ..told("textbox", "", [130, 80, 220, 120])
        };
        assert_eq!(
            names(&all(lines(), &[pin])),
            ["Merge", "x", "Chart of rain"]
        );
        // Outside of the part that may be seen there is nothing.
        let page = painted(&shot(), lines(), [100, 150, 900, 650], &[]);
        assert_eq!(names(&page), ["Chart of rain"]);
    }

    #[test]
    fn the_same_words_have_the_same_key_and_others_never_do() {
        let row = |top, name| line(top, &[(name, 20), ("Delete", 200)]);
        let key = |things: &[Thing], at: usize| {
            let its = things.iter().filter(|one| one.name == "Delete");
            its.map(|one| one.key.clone()).nth(at).unwrap()
        };
        let before = all(vec![row(20, "Rain"), row(60, "Snow")], &[]);
        // One more comes in front of them.
        let after = all(
            vec![row(20, "Wind"), row(60, "Rain"), row(100, "Snow")],
            &[],
        );
        assert_eq!(key(&after, 1), key(&before, 0));
        assert_eq!(key(&after, 2), key(&before, 1));
        assert!((0..2).all(|at| key(&before, at) != key(&after, 0)));
        // Two rows that are alike cannot be told apart but by their number.
        let twice = all(vec![row(20, "Rain"), row(60, "Rain")], &[]);
        assert_ne!(key(&twice, 0), key(&twice, 1));
    }

    #[test]
    fn a_yes_belongs_to_the_question_above_it() {
        let lines = vec![
            line(20, &[("Delete", 20), ("profile", 62)]),
            line(200, &[("Overwrite", 20), ("this", 80), ("one?", 110)]),
            line(230, &[("Yes", 20), ("No", 100)]),
            line(250, &[("Send", 20)]),
        ];
        let things = all(lines, &[]);
        let yes = things.iter().find(|one| one.name == "Yes").unwrap();
        assert_eq!(above(&things, yes), "Overwrite this one?");
    }
}

//! Comparing names the way people mean them.
//!
//! Shared folders, store catalogues and what someone types all spell the same
//! album differently: "Björk" and "Bjork", "Simon & Garfunkel" and "Simon and
//! Garfunkel", "Paranoid Andriod" for "Paranoid Android". Everything here is pure,
//! so search, matching and typo correction agree on what "the same name" means.

/// Lower case, without accents, `&` as "and", apostrophes dropped and any other
/// punctuation as a space. "Guns N' Roses" is "guns n roses", "Sigur Rós" is
/// "sigur ros".
#[must_use]
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in compose_kana(s).chars().map(narrow) {
        match c {
            '&' | '+' => out.push_str(" and "),
            '\'' | '’' | '‘' | '`' | '´' => {}
            // Accents written as separate marks (decomposed, as macOS names files)
            // go the same way as precomposed ones.
            c if is_combining_mark(c) => {}
            c if c.is_alphanumeric() => {
                // "İ" lowercases to an "i" and a separate dot.
                for lower in c.to_lowercase().filter(|&l| !is_combining_mark(l)) {
                    push_folded(&mut out, lower);
                }
            }
            _ => out.push(' '),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Kana with their voiced marks written apart ("か" and U+3099, as macOS names files) as the one
/// letter they are ("が"), so the mark isn't lost: "が" and "か" are other letters. The same for
/// the Cyrillic and Greek letters whose mark makes another letter ("й", "ё", "ά"). Latin
/// accents are left apart, to be folded away.
#[must_use]
pub fn compose_kana(s: &str) -> std::borrow::Cow<'_, str> {
    const VOICED: [(&str, &str); 2] = [
        ("かきくけこさしすせそたちつてとはひふへほうゝ", "がぎぐげござじずぜぞだぢづでどばびぶべぼゔゞ"),
        (
            "カキクケコサシスセソタチツテトハヒフヘホウワヰヱヲヽ",
            "ガギグゲゴザジズゼゾダヂヅデドバビブベボヴヷヸヹヺヾ",
        ),
    ];
    const SEMI: [(&str, &str); 2] = [("はひふへほ", "ぱぴぷぺぽ"), ("ハヒフヘホ", "パピプペポ")];
    // Cyrillic and Greek letters with their marks written apart: "и\u{306}" is "й", not "и".
    const BREVE: [(&str, &str); 1] = [("иИуУ", "йЙўЎ")];
    const DIAERESIS: [(&str, &str); 2] = [("еЕіІ", "ёЁїЇ"), ("ιυΙΥ", "ϊϋΪΫ")];
    const ACUTE: [(&str, &str); 1] = [("αεηιουωΑΕΗΙΟΥΩ", "άέήίόύώΆΈΉΊΌΎΏ")];
    if !s.contains(['\u{3099}', '\u{309A}', '\u{306}', '\u{308}', '\u{301}']) {
        return std::borrow::Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let table: &[(&str, &str)] = match c {
            '\u{3099}' => &VOICED,
            '\u{309A}' => &SEMI,
            '\u{306}' => &BREVE,
            '\u{308}' => &DIAERESIS,
            '\u{301}' => &ACUTE,
            _ => {
                out.push(c);
                continue;
            }
        };
        let composed = out.chars().last().and_then(|base| {
            table
                .iter()
                .find_map(|(bases, marked)| bases.chars().position(|b| b == base).and_then(|i| marked.chars().nth(i)))
        });
        match composed {
            Some(letter) => {
                out.pop();
                out.push(letter);
            }
            None => out.push(c),
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Full-width forms ("ＡＢＣ", "１９９９", "＆"), as Japanese and Chinese tags often have
/// them, as their plain ASCII letters; the ideographic space as a space.
pub(crate) fn narrow(c: char) -> char {
    match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

/// A combining diacritical mark: the accent of a decomposed letter like "o\u{308}".
pub(crate) const fn is_combining_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

pub(crate) fn push_folded(out: &mut String, c: char) {
    let plain = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' => "s",
        'ß' => "ss",
        'ţ' | 'ť' => "t",
        'þ' => "th",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        other => {
            out.push(other);
            return;
        }
    };
    out.push_str(plain);
}

/// The words of a name, folded ([`fold`]).
#[must_use]
pub fn words(s: &str) -> Vec<String> {
    fold(s).split_whitespace().map(str::to_owned).collect()
}

/// Whether `s` has letters or digits outside plain ASCII that [`fold`] changes.
#[must_use]
pub fn has_accents(s: &str) -> bool {
    s.chars().any(|c| c.is_alphanumeric() && !c.is_ascii())
}

/// Edits (insert, delete, replace, swap two neighbours) between two strings.
#[must_use]
pub fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() || b.is_empty() {
        return a.len().max(b.len());
    }
    // Optimal string alignment: Levenshtein plus adjacent transpositions ("teh").
    let width = b.len() + 1;
    let mut d = vec![0usize; (a.len() + 1) * width];
    for (i, row) in d.chunks_mut(width).enumerate() {
        row[0] = i;
    }
    for (j, cell) in d.iter_mut().enumerate().take(width) {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best =
                (d[(i - 1) * width + j] + 1).min(d[i * width + j - 1] + 1).min(d[(i - 1) * width + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[(i - 2) * width + j - 2] + 1);
            }
            d[i * width + j] = best;
        }
    }
    d[a.len() * width + b.len()]
}

/// How many typos a word of this many letters may carry and still be the same
/// word: none up to 3 ("Air" isn't "Aid"), one up to 7, then two, then three.
#[must_use]
pub const fn typo_budget(len: usize) -> usize {
    match len {
        0..=3 => 0,
        4..=7 => 1,
        8..=12 => 2,
        _ => 3,
    }
}

/// Whether two folded words are the same word, allowing typos for their length.
/// Numbers never are: "Track 1" isn't "Track 2".
#[must_use]
pub fn same_word(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if is_numeral(a) || is_numeral(b) {
        return false;
    }
    let len = a.chars().count().min(b.chars().count());
    let budget = typo_budget(len);
    budget > 0 && a.chars().count().abs_diff(b.chars().count()) <= budget && edit_distance(a, b) <= budget
}

/// Digits, or a roman numeral up to 20 ("Part II").
fn is_numeral(word: &str) -> bool {
    word.chars().all(|c| c.is_ascii_digit())
        || matches!(
            word,
            "i" | "ii"
                | "iii"
                | "iv"
                | "v"
                | "vi"
                | "vii"
                | "viii"
                | "ix"
                | "x"
                | "xi"
                | "xii"
                | "xiii"
                | "xiv"
                | "xv"
                | "xvi"
                | "xvii"
                | "xviii"
                | "xix"
                | "xx"
        )
}

fn numerals(words: &[String]) -> Vec<&str> {
    let mut n: Vec<&str> = words.iter().map(String::as_str).filter(|w| is_numeral(w)).collect();
    n.sort_unstable();
    n
}

fn word_score(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    if !same_word(a, b) {
        return 0.0;
    }
    let longest = a.chars().count().max(b.chars().count());
    1.0 - ratio(edit_distance(a, b), longest)
}

#[allow(clippy::cast_precision_loss, reason = "word lengths are tiny")]
fn ratio(n: usize, of: usize) -> f32 {
    n as f32 / of.max(1) as f32
}

/// How alike two names are, from 0 (nothing in common) to 1 (the same once folded).
///
/// Words are paired with their closest match (typos allowed by [`same_word`]), and
/// the names are also compared run together, so "OKNOTOK" and "OK NOT OK" agree.
/// Numbers must agree exactly: "Part 1" and "Part 2" score low.
#[must_use]
pub fn similarity(a: &str, b: &str) -> f32 {
    let (wa, wb) = (words(a), words(b));
    if wa.is_empty() || wb.is_empty() {
        return 0.0;
    }
    if numerals(&wa) != numerals(&wb) {
        return 0.0;
    }

    let mut used = vec![false; wb.len()];
    let mut total = 0.0;
    for word in &wa {
        let best = (0..wb.len())
            .filter(|&j| !used[j])
            .map(|j| (j, word_score(word, &wb[j])))
            .filter(|(_, s)| *s > 0.0)
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((j, score)) = best {
            used[j] = true;
            total += score;
        }
    }
    #[allow(clippy::cast_precision_loss, reason = "word counts are tiny")]
    let paired = 2.0 * total / (wa.len() + wb.len()) as f32;

    let (ja, jb) = (wa.concat(), wb.concat());
    let joined = if ja == jb {
        1.0
    } else {
        let shorter = ja.chars().count().min(jb.chars().count());
        let d = edit_distance(&ja, &jb);
        if d <= typo_budget(shorter) { 1.0 - ratio(d, ja.chars().count().max(jb.chars().count())) } else { 0.0 }
    };
    paired.max(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_case_accents_and_punctuation() {
        assert_eq!(fold("Björk"), "bjork");
        assert_eq!(fold("Bjo\u{308}rk"), "bjork", "decomposed accents too");
        assert_eq!(fold("Sigur Rós – Ágætis byrjun"), "sigur ros agaetis byrjun");
        assert_eq!(fold("Simon & Garfunkel"), "simon and garfunkel");
        assert_eq!(fold("Guns N' Roses"), "guns n roses");
        assert_eq!(fold("Don’t Stop Me Now"), "dont stop me now");
        assert_eq!(fold("AC/DC"), "ac dc");
        assert_eq!(fold("Motörhead"), "motorhead");
        assert_eq!(fold("Straße"), "strasse");
        assert_eq!(fold("İbrahim Tatlıses"), "ibrahim tatlises");
        assert!(has_accents("Beyoncé") && !has_accents("Beyonce"));
    }

    #[test]
    fn counts_edits_with_swaps() {
        assert_eq!(edit_distance("radiohead", "radiohed"), 1);
        assert_eq!(edit_distance("andriod", "android"), 1, "a swap is one edit");
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }

    #[test]
    fn short_words_and_numbers_need_to_match_exactly() {
        assert!(same_word("radiohed", "radiohead"));
        assert!(same_word("computr", "computer"));
        assert!(!same_word("air", "aid"), "three letters allow no typo");
        assert!(!same_word("1", "2"));
        assert!(!same_word("ii", "iii"));
        assert!(!same_word("intro", "outro"));
        assert!(!same_word("morrissey", "morrison"), "nine letters allow two typos, not three");
        assert!(!same_word("1980", "1980s"), "a number isn't a word with a typo");
    }

    #[test]
    fn near_names_are_close_and_different_ones_are_not() {
        assert!(similarity("Paranoid Andriod", "Paranoid Android") > 0.9);
        assert!(similarity("OKNOTOK", "OK NOT OK") > 0.99);
        assert!(similarity("The Beatles", "the beatles") > 0.99);
        assert!(similarity("Simon and Garfunkel", "Simon & Garfunkel") > 0.99);
        assert!(similarity("Track 1", "Track 2") < 0.01, "numbers must agree");
        assert!(similarity("Part I", "Part II") < 0.01);
        assert!(similarity("Love Song", "Love Gun") < 0.6);
        assert!(similarity("Time", "Money") < 0.01);
        assert!(similarity("", "x") < f32::EPSILON);
    }

    #[test]
    fn the_closest_name_scores_highest() {
        let rumours = |typed| similarity(typed, "Fleetwood Mac Rumours");
        assert!(rumours("Rumours Fleetwood Mac") > 0.99, "word order doesn't matter");
        assert!((0.9..0.99).contains(&rumours("Fleetwood Mac Rumors")), "a typo is close, not the same");
        assert!((0.75..0.85).contains(&rumours("Fleetwood Rumours")), "a missing word counts against it");
        assert!(rumours("Fleetwood Mac Tusk") < 0.7);
        // An extra word doesn't take the place of one that matches.
        assert!(similarity("Queen Live at Wembley", "Live at Wembley") > 0.8);
    }
}

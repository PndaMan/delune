//! Fixing typos in what someone searched for.
//!
//! Soulseek needs every word spelled the way shared folders spell it, so one typo
//! ("radiohed ok computr") finds nothing. Catalogues are more forgiving: Deezer
//! answers "radiohed" with Radiohead, and the library knows its own artists. Those
//! names are the vocabulary here: each typed word that isn't in it is swapped for
//! the closest word that is, within a typo or two for its length. A correction is
//! only offered when the words it swaps in all come from one known name, so it
//! never stitches together an artist that doesn't exist.

use std::collections::HashMap;

use delune_core::text::{edit_distance, fold, same_word};

/// One known word: as it's written, and the names it appears in.
struct Known<'a> {
    display: &'a str,
    /// Index of the first name it appears in; earlier names are better known.
    first: usize,
}

/// A word of a name as it's written, without punctuation around it.
fn display(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

/// `typed` with its typos fixed from `names` (artists, or "artist album"), best
/// known first. `None` when nothing needs fixing or no fix is safe.
///
/// ```
/// use delune_resolve::correct::correct;
/// let names = ["Radiohead".to_owned(), "Radiohead OK Computer".to_owned()];
/// assert_eq!(correct("radiohed ok computr", &names).as_deref(), Some("Radiohead ok Computer"));
/// assert_eq!(correct("radiohead", &names), None);
/// ```
#[must_use]
pub fn correct(typed: &str, names: &[String]) -> Option<String> {
    let mut vocabulary: HashMap<String, Known<'_>> = HashMap::new();
    let name_words: Vec<Vec<String>> = names.iter().map(|n| delune_core::text::words(n)).collect();
    for (index, name) in names.iter().enumerate() {
        for word in name.split_whitespace() {
            let shown = display(word);
            let key = fold(shown);
            if key.is_empty() || key.contains(' ') {
                continue;
            }
            vocabulary.entry(key).or_insert(Known { display: shown, first: index });
        }
    }
    if vocabulary.is_empty() {
        return None;
    }

    let tokens: Vec<&str> = typed.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut swapped: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        let key = fold(token);
        if key.is_empty() || key.contains(' ') || vocabulary.contains_key(&key) {
            out.push(token.to_owned());
            i += 1;
            continue;
        }
        // Two words typed as one ("okcomputer") or one typed as two ("radio head").
        if let Some(next) = tokens.get(i + 1).map(|t| fold(t))
            && let Some(known) = vocabulary.get(&format!("{key}{next}"))
        {
            out.push(known.display.to_owned());
            swapped.push(format!("{key}{next}"));
            i += 2;
            continue;
        }
        if let Some((left, right)) = split_known(&key, &vocabulary) {
            out.push(format!("{} {}", vocabulary[&left].display, vocabulary[&right].display));
            swapped.extend([left, right]);
            i += 1;
            continue;
        }
        let closest = vocabulary
            .iter()
            .filter(|(word, _)| same_word(&key, word))
            .min_by_key(|(word, known)| (edit_distance(&key, word), known.first, (*word).clone()));
        match closest {
            Some((word, known)) => {
                out.push(known.display.to_owned());
                swapped.push(word.clone());
            }
            None => out.push(token.to_owned()),
        }
        i += 1;
    }
    if swapped.is_empty() {
        return None;
    }
    // Every swapped-in word from one name, so the fix is something that exists.
    let coherent = name_words.iter().any(|words| swapped.iter().all(|s| words.contains(s)));
    coherent.then(|| out.join(" "))
}

/// A word that is two known words run together, each at least two letters.
fn split_known(key: &str, vocabulary: &HashMap<String, Known<'_>>) -> Option<(String, String)> {
    let chars: Vec<char> = key.chars().collect();
    (2..chars.len().saturating_sub(1)).find_map(|at| {
        let (left, right): (String, String) = (chars[..at].iter().collect(), chars[at..].iter().collect());
        (vocabulary.contains_key(&left) && vocabulary.contains_key(&right)).then_some((left, right))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn fixes_one_typo_per_word() {
        let known = names(&["Radiohead", "Radiohead OK Computer", "Radiohead Kid A"]);
        assert_eq!(correct("radiohed", &known).as_deref(), Some("Radiohead"));
        assert_eq!(correct("Radiohead Ok Comptuer", &known).as_deref(), Some("Radiohead Ok Computer"));
        assert_eq!(correct("radiohead kid a", &known), None, "nothing to fix");
    }

    #[test]
    fn fixes_accents_and_spacing() {
        let known = names(&["Sigur Rós", "Sigur Rós Ágætis byrjun", "Daft Punk Discovery"]);
        assert_eq!(correct("sigur ros agatis byrjn", &known).as_deref(), Some("sigur ros Ágætis byrjun"));
        assert_eq!(correct("daftpunk discovery", &known).as_deref(), Some("Daft Punk discovery"));
        assert_eq!(correct("daft punk disco very", &known).as_deref(), Some("daft punk Discovery"));
    }

    #[test]
    fn never_invents_a_name() {
        let known = names(&["Burial", "Burial Untrue", "Four Tet"]);
        assert_eq!(correct("air", &known), None, "short words need to be spelled right");
        assert_eq!(correct("buriel untrue", &known).as_deref(), Some("Burial untrue"));
        assert_eq!(correct("four tett", &known), None, "three-letter words take no typos");
        assert_eq!(correct("buriel fuor", &known), None, "swaps from two different names");
        assert_eq!(correct("anything", &[]), None);
    }
}

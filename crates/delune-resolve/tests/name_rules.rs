//! Rules every artist, album and song name must follow, tried on made-up names.
//! To look for new bugs, raise `CASES` to 20,000 for a run.

use delune_core::album_match::{artist_key, title_key};
use delune_core::text::{fold, similarity};
use delune_resolve::query::{
    MOST_ALBUM_QUERIES, album_queries, broader_queries, clean_title, search_query, split_video_title, strip_edition,
};
use proptest::prelude::*;

/// Names tried per rule.
const CASES: u32 = 512;

/// A word as titles have them, awkward ones included.
fn word() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => "[A-Z][a-z]{2,8}",
        1 => "[0-9]{1,4}",
        3 => prop::sample::select(vec![
            "AC/DC", "Björk", "(What's", "(III)", "(G)I-DLE", "f(x)", "&", "Live", "Vol. 2", "1984", "Mix", "宇多田",
            "Édition", "-", "Single", "With",
        ])
        .prop_map(str::to_owned),
    ]
}

/// A title with at least one letter or digit, without a dash at either end.
fn title() -> impl Strategy<Value = String> {
    prop::collection::vec(word(), 1..5)
        .prop_map(|words| words.join(" "))
        .prop_filter("not a title", |t| !fold(t).is_empty() && t.trim_matches('-') == t)
}

/// A single plain word, "Discovery".
fn plain_word() -> impl Strategy<Value = String> {
    "[A-Z][a-z]{2,8}"
}

fn edition() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        " (Deluxe Edition)",
        " [2011 Remaster]",
        " (Remastered)",
        " (10th Anniversary Edition)",
        " (Deluxe)",
    ])
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn no_name_can_crash_it(a in ".*", b in ".*") {
        let _ = (clean_title(&a), strip_edition(&a), search_query(Some(&b), &a), split_video_title(&a, &b));
        let _ = (broader_queries(&a), album_queries(&b, &a), title_key(&a), artist_key(&b), similarity(&a, &b));
    }

    #[test]
    fn folding_twice_changes_nothing(name in ".*") {
        prop_assert_eq!(fold(&fold(&name)), fold(&name));
    }

    #[test]
    fn a_title_never_becomes_an_empty_search(title in title()) {
        prop_assert!(!fold(&clean_title(&title)).is_empty());
        prop_assert!(!fold(&strip_edition(&title)).is_empty());
        prop_assert!(!album_queries("Crystal Castles", &title).is_empty());
    }

    #[test]
    fn a_title_in_brackets_keeps_its_words(a in plain_word(), b in plain_word(), edition in edition()) {
        prop_assert_eq!(clean_title(&format!("({a} {b}){edition}")), clean_title(&format!("{a} {b}")));
    }

    #[test]
    fn an_edition_in_brackets_is_not_searched_for(title in title(), edition in edition()) {
        prop_assert_eq!(clean_title(&format!("{title}{edition}")), clean_title(&title));
    }

    #[test]
    fn an_edition_is_the_same_album(title in title(), edition in edition()) {
        prop_assert_eq!(title_key(&format!("{title}{edition}")), title_key(&title));
    }

    #[test]
    fn numbered_albums_stay_apart(title in plain_word(), a in 1u32..30, b in 1u32..30) {
        prop_assume!(a != b);
        let (a, b) = (format!("{title} {a}"), format!("{title} {b}"));
        prop_assert_ne!(title_key(&a), title_key(&b));
        prop_assert!(similarity(&a, &b) < 0.01);
    }

    #[test]
    fn alike_both_ways_round(a in title(), b in title()) {
        prop_assert!((similarity(&a, &b) - similarity(&b, &a)).abs() < 1e-5);
        prop_assert!((0.0..=1.0).contains(&similarity(&a, &b)));
    }

    #[test]
    fn album_searches_are_few_usable_and_different(artist in title(), album in title()) {
        let queries = album_queries(&artist, &album);
        prop_assert!(queries.len() <= MOST_ALBUM_QUERIES);
        for (i, query) in queries.iter().enumerate() {
            prop_assert!(query.chars().count() >= 3);
            prop_assert!(!queries[..i].iter().any(|q| q.to_lowercase() == query.to_lowercase()));
        }
    }

    #[test]
    fn a_video_on_the_artists_channel_keeps_its_song(artist in plain_word(), song in title()) {
        let (by, title) = split_video_title(&format!("{artist} - {song} (Official Video)"), &format!("{artist}VEVO"));
        prop_assert_eq!(by, artist);
        prop_assert_eq!(title, clean_title(&song));
    }
}

//! How often an album hunt finds a complete copy, before and after smarter matching.
//!
//! Each case is an album as Deezer lists it and one folder as a peer shares it,
//! modelled on real Soulseek shares: accents left out, "&" for "and", long titles
//! shortened, editions named differently, typos in file names, files without
//! lengths. Some folders are the wrong album (live takes, tributes, an EP) and must
//! never count.
//!
//! A peer answers a search with the files whose whole path holds every searched
//! word, compared case-insensitively but with accents as written. "Before" is the
//! old way: [`search_query`], then [`broader_queries`], stopping at the first search
//! anything answers, and titles matched exactly. "After" is [`album_queries`] tried
//! until one gives a complete copy, files from the artist ([`names_artist`]), and
//! near titles.

use delune_core::{Codec, Quality};
use delune_resolve::query::{album_queries, broader_queries, search_query};

use crate::album_check::{ExpectedTrack, OfferedTrack, assess_with, names_artist};

const CD: Quality = Quality::lossless(Codec::Flac, 16, 44_100);

struct Case {
    artist: &'static str,
    album: &'static str,
    tracks: &'static [(&'static str, u32)],
    folder: &'static str,
    /// File names, and the length the peer reports (if it does).
    files: &'static [(&'static str, Option<u32>)],
    /// Whether this folder is the album.
    is_album: bool,
}

const OKC: &[(&str, u32)] = &[
    ("Airbag", 284),
    ("Paranoid Android", 383),
    ("Subterranean Homesick Alien", 267),
    ("Exit Music (For A Film)", 264),
    ("Karma Police", 264),
];
const DSOTM: &[(&str, u32)] =
    &[("Speak to Me", 67), ("Breathe (In the Air)", 169), ("On the Run", 225), ("Time", 413), ("Money", 382)];
const ZIGGY: &[(&str, u32)] = &[
    ("Five Years - 2012 Remaster", 282),
    ("Soul Love - 2012 Remaster", 214),
    ("Moonage Daydream - 2012 Remaster", 280),
    ("Starman - 2012 Remaster", 254),
    ("It Ain't Easy - 2012 Remaster", 178),
];
const HOMOGENIC: &[(&str, u32)] =
    &[("Hunter", 255), ("Jóga", 305), ("Unravel", 201), ("Bachelorette", 312), ("All Neon Like", 353)];
const AGAETIS: &[(&str, u32)] =
    &[("Intro", 96), ("Svefn-g-englar", 604), ("Starálfur", 407), ("Flugufrelsarinn", 467), ("Ný batterí", 492)];
const WTT: &[(&str, u32)] = &[
    ("No Church In The Wild", 272),
    ("Lift Off", 266),
    ("Niggas In Paris", 219),
    ("Otis", 178),
    ("Gotta Have It", 140),
];
const PURPLE: &[(&str, u32)] = &[
    ("Let's Go Crazy", 279),
    ("Take Me With U", 234),
    ("The Beautiful Ones", 314),
    ("Computer Blue", 239),
    ("Darling Nikki", 254),
];
const PAWN: &[(&str, u32)] =
    &[("On The Bound", 323), ("To Your Love", 221), ("Limp", 211), ("Love Ridden", 203), ("Paper Bag", 220)];
const HIGH_VIOLET: &[(&str, u32)] = &[
    ("Terrible Love", 279),
    ("Sorrow", 205),
    ("Anyone's Ghost", 175),
    ("Little Faith", 276),
    ("Afraid of Everyone", 259),
];
const DISCOVERY: &[(&str, u32)] = &[
    ("One More Time", 320),
    ("Aerodynamic", 207),
    ("Digital Love", 301),
    ("Harder, Better, Faster, Stronger", 224),
    ("Crescendolls", 211),
];

const CASES: &[Case] = &[
    // Named as Deezer names it: everyone finds it.
    Case {
        artist: "Radiohead",
        album: "OK Computer",
        tracks: OKC,
        folder: "Music\\Radiohead\\1997 - OK Computer [FLAC]",
        files: &[
            ("01 - Airbag.flac", Some(285)),
            ("02 - Paranoid Android.flac", Some(383)),
            ("03 - Subterranean Homesick Alien.flac", Some(267)),
            ("04 - Exit Music (For a Film).flac", Some(264)),
            ("05 - Karma Police.flac", Some(264)),
        ],
        is_album: true,
    },
    // Deezer's edition in brackets, plain folder.
    Case {
        artist: "Daft Punk",
        album: "Discovery (Deluxe Edition)",
        tracks: DISCOVERY,
        folder: "@@shares\\Daft Punk - Discovery (2001) [FLAC]",
        files: &[
            ("01. One More Time.flac", Some(320)),
            ("02. Aerodynamic.flac", Some(207)),
            ("03. Digital Love.flac", Some(301)),
            ("04. Harder Better Faster Stronger.flac", Some(224)),
            ("05. Crescendolls.flac", Some(211)),
        ],
        is_album: true,
    },
    // A leading "The" left off the folder.
    Case {
        artist: "The National",
        album: "High Violet",
        tracks: HIGH_VIOLET,
        folder: "flac\\National - High Violet",
        files: &[
            ("01 Terrible Love.flac", Some(279)),
            ("02 Sorrow.flac", Some(205)),
            ("03 Anyone's Ghost.flac", Some(175)),
            ("04 Little Faith.flac", Some(276)),
            ("05 Afraid Of Everyone.flac", Some(259)),
        ],
        is_album: true,
    },
    // Accents left out of the folder.
    Case {
        artist: "Björk",
        album: "Homogenic",
        tracks: HOMOGENIC,
        folder: "Music\\Bjork\\Bjork - Homogenic (1997) [FLAC]",
        files: &[
            ("01 - Hunter.flac", Some(255)),
            ("02 - Joga.flac", Some(305)),
            ("03 - Unravel.flac", Some(201)),
            ("04 - Bachelorette.flac", Some(312)),
            ("05 - All Neon Like.flac", Some(353)),
        ],
        is_album: true,
    },
    Case {
        artist: "Sigur Rós",
        album: "Ágætis byrjun",
        tracks: AGAETIS,
        folder: "Sigur Ros\\1999 - Agaetis Byrjun",
        files: &[
            ("01 Intro.flac", Some(96)),
            ("02 Svefn-g-englar.flac", Some(604)),
            ("03 Staralfur.flac", Some(407)),
            ("04 Flugufrelsarinn.flac", Some(467)),
            ("05 Ny Batteri.flac", Some(492)),
        ],
        is_album: true,
    },
    // "&" for "and", a long title shortened, and remaster notes on Deezer's tracks.
    Case {
        artist: "David Bowie",
        album: "The Rise and Fall of Ziggy Stardust and the Spiders from Mars (2012 Remaster)",
        tracks: ZIGGY,
        folder: "Bowie\\David Bowie - The Rise & Fall Of Ziggy Stardust",
        files: &[
            ("01 Five Years.flac", None),
            ("02 Soul Love.flac", None),
            ("03 Moonage Daydream.flac", None),
            ("04 Starman.flac", None),
            ("05 It Ain't Easy.flac", None),
        ],
        is_album: true,
    },
    // Two credited artists, the folder names one.
    Case {
        artist: "JAY-Z & Kanye West",
        album: "Watch The Throne (Deluxe)",
        tracks: WTT,
        folder: "Rap\\Jay-Z - Watch The Throne (2011) [FLAC 16-44]",
        files: &[
            ("01 No Church In The Wild.flac", Some(272)),
            ("02 Lift Off.flac", Some(266)),
            ("03 Niggas In Paris.flac", Some(219)),
            ("04 Otis.flac", Some(178)),
            ("05 Gotta Have It.flac", Some(140)),
        ],
        is_album: true,
    },
    // An edition word outside brackets that the folder doesn't have.
    Case {
        artist: "Prince",
        album: "Purple Rain Deluxe (Expanded Edition)",
        tracks: PURPLE,
        folder: "Prince\\Purple Rain (2017 Expanded) FLAC",
        files: &[
            ("01 Let's Go Crazy.flac", Some(279)),
            ("02 Take Me With U.flac", Some(234)),
            ("03 The Beautiful Ones.flac", Some(314)),
            ("04 Computer Blue.flac", Some(239)),
            ("05 Darling Nikki.flac", Some(254)),
        ],
        is_album: true,
    },
    // A very long title the folder cuts short.
    Case {
        artist: "Fiona Apple",
        album: "When The Pawn Hits The Conflicts He Thinks Like A King",
        tracks: PAWN,
        folder: "Fiona Apple - When The Pawn (1999)",
        files: &[
            ("01 On The Bound.flac", Some(323)),
            ("02 To Your Love.flac", Some(221)),
            ("03 Limp.flac", Some(211)),
            ("04 Love Ridden.flac", Some(203)),
            ("05 Paper Bag.flac", Some(220)),
        ],
        is_album: true,
    },
    // Typos in file names, and no lengths reported.
    Case {
        artist: "Radiohead",
        album: "OK Computer",
        tracks: OKC,
        folder: "Radiohead - OK Computer",
        files: &[
            ("01 - Airbag.flac", None),
            ("02 - Paranoid Andriod.flac", None),
            ("03 - Subterranian Homesick Alien.flac", None),
            ("04 - Exit Music.flac", None),
            ("05 - Karma Police.flac", None),
        ],
        is_album: true,
    },
    // The artist in every file name and no track numbers.
    Case {
        artist: "Pink Floyd",
        album: "The Dark Side of the Moon",
        tracks: DSOTM,
        folder: "Pink Floyd\\The Dark Side Of The Moon",
        files: &[
            ("Pink Floyd - Speak To Me.flac", Some(67)),
            ("Pink Floyd - Breathe.flac", Some(169)),
            ("Pink Floyd - On The Run.flac", Some(226)),
            ("Pink Floyd - Time.flac", Some(412)),
            ("Pink Floyd - Money.flac", Some(382)),
        ],
        is_album: true,
    },
    // Names that say nothing, lengths that do.
    Case {
        artist: "Pink Floyd",
        album: "The Dark Side of the Moon",
        tracks: DSOTM,
        folder: "rips\\Pink Floyd - Dark Side of the Moon (MFSL)",
        files: &[
            ("Track01.flac", Some(67)),
            ("Track02.flac", Some(170)),
            ("Track03.flac", Some(225)),
            ("Track04.flac", Some(413)),
            ("Track05.flac", Some(382)),
        ],
        is_album: true,
    },
    // A typo in the folder name: still out of reach of any search.
    Case {
        artist: "Radiohead",
        album: "OK Computer",
        tracks: OKC,
        folder: "Radiohed - Ok Computor",
        files: &[
            ("01 Airbag.flac", Some(284)),
            ("02 Paranoid Android.flac", Some(383)),
            ("03 Subterranean Homesick Alien.flac", Some(267)),
            ("04 Exit Music (For a Film).flac", Some(264)),
            ("05 Karma Police.flac", Some(264)),
        ],
        is_album: true,
    },
    // Wrong albums: a live set, an EP, a tribute, a live recording with the studio names.
    Case {
        artist: "Radiohead",
        album: "OK Computer",
        tracks: OKC,
        folder: "Radiohead - OK Computer Live in Paris (bootleg)",
        files: &[
            ("01 Airbag (Live).flac", None),
            ("02 Paranoid Android (Live).flac", None),
            ("03 Subterranean Homesick Alien (Live).flac", None),
            ("04 Exit Music (Live).flac", None),
            ("05 Karma Police (Live).flac", None),
        ],
        is_album: false,
    },
    Case {
        artist: "Radiohead",
        album: "OK Computer",
        tracks: OKC,
        folder: "Radiohead - No Surprises EP (OK Computer era)",
        files: &[
            ("01 No Surprises.flac", Some(229)),
            ("02 Palo Alto.flac", Some(224)),
            ("03 How I Made My Millions.flac", Some(186)),
            ("04 Airbag.flac", Some(284)),
        ],
        is_album: false,
    },
    Case {
        artist: "Radiohead",
        album: "OK Computer",
        tracks: OKC,
        folder: "Easy Star All-Stars - Radiodread (a reggae OK Computer)",
        files: &[
            ("01 Airbag.flac", None),
            ("02 Paranoid Android.flac", None),
            ("03 Subterranean Homesick Alien.flac", None),
            ("04 Exit Music (For a Film).flac", None),
            ("05 Karma Police.flac", None),
        ],
        is_album: false,
    },
    Case {
        artist: "Pink Floyd",
        album: "The Dark Side of the Moon",
        tracks: DSOTM,
        folder: "Pink Floyd - Dark Side of the Moon Live at Wembley 1974",
        files: &[
            ("01 Speak to Me.flac", Some(150)),
            ("02 Breathe.flac", Some(200)),
            ("03 On the Run.flac", Some(300)),
            ("04 Time.flac", Some(480)),
            ("05 Money.flac", Some(520)),
        ],
        is_album: false,
    },
];

/// The files of `case` a peer returns for `query`: those whose path holds every word.
fn answer<'a>(case: &'a Case, query: &str) -> Vec<&'a (&'static str, Option<u32>)> {
    let split = |s: &str| -> Vec<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
    };
    let terms = split(query);
    case.files
        .iter()
        .filter(|(name, _)| {
            let words = split(&format!("{}\\{name}", case.folder));
            terms.iter().all(|t| words.contains(t))
        })
        .collect()
}

fn complete(case: &Case, files: &[&(&str, Option<u32>)], near: bool) -> bool {
    let expected: Vec<ExpectedTrack> = case
        .tracks
        .iter()
        .enumerate()
        .map(|(i, (title, secs))| ExpectedTrack {
            disc: 1,
            position: u32::try_from(i + 1).unwrap(),
            title: (*title).to_owned(),
            duration_secs: Some(*secs),
        })
        .collect();
    let offered: Vec<OfferedTrack> =
        files.iter().map(|(name, secs)| OfferedTrack::from_file_name(name, *secs, Some(CD))).collect();
    assess_with(&expected, &offered, near).complete()
}

fn before(case: &Case) -> bool {
    let first = search_query(Some(case.artist), case.album);
    let queries = std::iter::once(first.clone()).chain(broader_queries(&first));
    for query in queries {
        let files = answer(case, &query);
        if !files.is_empty() {
            return complete(case, &files, false);
        }
    }
    false
}

fn after(case: &Case) -> bool {
    album_queries(case.artist, case.album).iter().any(|query| {
        let files = answer(case, query);
        let path = files.first().map(|(name, _)| format!("{}\\{name}", case.folder));
        let from_artist = path.is_some_and(|p| names_artist(&p, case.artist));
        let lengths = files.iter().all(|(_, secs)| secs.is_some());
        !files.is_empty() && (from_artist || lengths) && complete(case, &files, true)
    })
}

#[test]
fn smarter_matching_finds_more_albums_and_no_wrong_ones() {
    let albums: Vec<&Case> = CASES.iter().filter(|c| c.is_album).collect();
    let wrong: Vec<&Case> = CASES.iter().filter(|c| !c.is_album).collect();
    let hits = |found: fn(&Case) -> bool| albums.iter().filter(|c| found(c)).count();
    let (old, new) = (hits(before), hits(after));
    println!("albums found: before {old}/{n}, after {new}/{n}", n = albums.len());
    for case in &albums {
        println!("  {:<5} {:<5} {} - {}", before(case), after(case), case.artist, case.album);
    }

    assert_eq!(albums.len(), 13);
    assert_eq!(old, 4, "the old way, measured");
    assert_eq!(new, 12, "only the folder with a typo in its own name stays out of reach");
    for case in &wrong {
        assert!(!before(case) && !after(case), "{} isn't {}", case.folder, case.album);
    }
}

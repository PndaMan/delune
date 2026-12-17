//! The arithmetic behind Explore, with no I/O, so every rule can be checked with
//! fixtures: how much each played album counts, which similar artists are trusted,
//! how albums score, what is filtered out, and how picks spread across rows.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::artwork::normalize;

/// Albums kept as seeds.
pub const SEEDS: usize = 25;
/// Fewer active seeds than this is too little to go on.
pub const MIN_SEEDS: usize = 3;
/// Picks in all, hero included.
pub const PICKS: usize = 25;
/// Of those, at most this many are more by artists the person already plays.
pub const MORE_FROM: usize = 6;
/// Picks by one artist.
pub const PER_ARTIST: usize = 2;
/// A row needs this many picks to be shown.
pub const MIN_ROW: usize = 2;
/// One source alone is trusted from this normalised similarity up.
pub const ALONE_AT_LEAST: f64 = 0.8;
/// Both sources agreeing multiplies the similarity by this.
pub const AGREEMENT: f64 = 1.6;
/// Plays fade with this many days since the last one.
const RECENCY_DAYS: f64 = 90.0;
/// An album with plays but no last-played date is treated as played this long ago.
const UNDATED_DAYS: f64 = 365.0;
/// Each dismissal of a pick multiplies its artist's score by this...
const DISMISSED_ARTIST: f64 = 0.5;
/// ...and the weight of the seeds it came from by this.
const DISMISSED_SEED: f64 = 0.8;
/// Each pick already in a seed's row makes the next from that seed count this much
/// less, so rows spread across seeds.
const SAME_SEED: f64 = 0.75;

const DAY: f64 = 86_400.0;

/// One album someone has played, with their own annotations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayedAlbum {
    /// The album's id in Navidrome.
    pub key: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub album: String,
    pub plays: u32,
    /// Unix seconds.
    pub last_played: Option<u64>,
    pub starred: bool,
    /// 0 when unrated, else 1 to 5.
    pub rating: u8,
    /// Navidrome's cover art id.
    pub cover: Option<String>,
}

/// How much one played album says about someone's taste:
/// `log1p(plays) × exp(−days since last play / 90)`, ×1.5 when starred and ×1.3 when
/// rated 4 or 5. A starred or well rated album nobody has played counts as one play.
#[must_use]
pub fn seed_weight(album: &PlayedAlbum, now: u64) -> f64 {
    let loved = album.starred || album.rating >= 4;
    let plays = if album.plays == 0 && loved { 1 } else { album.plays };
    #[allow(clippy::cast_precision_loss, reason = "days, far below f64's exact range")]
    let days = album.last_played.map_or(UNDATED_DAYS, |at| now.saturating_sub(at) as f64 / DAY);
    let mut weight = f64::from(plays).ln_1p() * (-days / RECENCY_DAYS).exp();
    if album.starred {
        weight *= 1.5;
    }
    if album.rating >= 4 {
        weight *= 1.3;
    }
    weight
}

/// The key two spellings of one artist share.
#[must_use]
pub fn artist_key(name: &str) -> String {
    let key = normalize(name);
    key.strip_prefix("the").filter(|rest| !rest.is_empty()).map_or(key.clone(), str::to_owned)
}

/// What someone dismissed, as it bears on scoring.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Penalties {
    /// Dismissals per artist key.
    pub artists: HashMap<String, u32>,
    /// Dismissals per seed key.
    pub seeds: HashMap<String, u32>,
}

impl Penalties {
    fn artist(&self, key: &str) -> f64 {
        DISMISSED_ARTIST.powi(i32::try_from(self.artists.get(key).copied().unwrap_or(0)).unwrap_or(i32::MAX))
    }

    fn seed(&self, key: &str) -> f64 {
        DISMISSED_SEED.powi(i32::try_from(self.seeds.get(key).copied().unwrap_or(0)).unwrap_or(i32::MAX))
    }
}

/// A played album chosen to shape someone's picks.
#[derive(Debug, Clone, PartialEq)]
pub struct SeedAlbum {
    pub album: PlayedAlbum,
    pub weight: f64,
    pub left_out: bool,
}

/// The top [`SEEDS`] albums by weight that aren't left out, plus any left-out ones
/// that would have ranked among them (so they can be put back). Dismissals lower the
/// seeds they came from. Albums with no weight never seed.
#[must_use]
pub fn seeds<S: std::hash::BuildHasher>(
    played: &[PlayedAlbum],
    now: u64,
    left_out: &HashSet<String, S>,
    penalties: &Penalties,
) -> Vec<SeedAlbum> {
    let mut seen = HashSet::new();
    let ranked: Vec<SeedAlbum> = played
        .iter()
        .filter(|a| seen.insert(a.key.clone()))
        .map(|a| SeedAlbum {
            weight: seed_weight(a, now) * penalties.seed(&a.key),
            left_out: left_out.contains(&a.key),
            album: a.clone(),
        })
        .filter(|s| s.weight > 0.0)
        .collect();
    top(ranked)
}

/// Seeds from the library, for someone whose plays can't be seen or are too few:
/// `albums` in the order they matter (starred, best rated, then newest), each
/// counting a little less than the one before.
#[must_use]
pub fn library_seeds<S: std::hash::BuildHasher>(
    albums: &[PlayedAlbum],
    left_out: &HashSet<String, S>,
    penalties: &Penalties,
) -> Vec<SeedAlbum> {
    let mut seen = HashSet::new();
    #[allow(clippy::cast_precision_loss, reason = "a list position, far below f64's exact range")]
    let ranked = albums
        .iter()
        .filter(|a| seen.insert(a.key.clone()))
        .enumerate()
        .map(|(i, a)| SeedAlbum {
            weight: 1.0 / (1.0 + i as f64 / 10.0) * penalties.seed(&a.key),
            left_out: left_out.contains(&a.key),
            album: a.clone(),
        })
        .collect();
    top(ranked)
}

/// The heaviest [`SEEDS`] that aren't left out, and the left-out ones among them.
fn top(mut ranked: Vec<SeedAlbum>) -> Vec<SeedAlbum> {
    ranked.sort_by(|a, b| b.weight.total_cmp(&a.weight).then_with(|| a.album.key.cmp(&b.album.key)));
    let mut active = 0;
    ranked
        .into_iter()
        .take_while(|s| {
            if active >= SEEDS {
                return false;
            }
            if !s.left_out {
                active += 1;
            }
            true
        })
        .collect()
}

/// A seed album's artist, with the seed weights rolled up.
#[derive(Debug, Clone, PartialEq)]
pub struct SeedArtist {
    pub key: String,
    pub name: String,
    pub artist_id: Option<String>,
    pub weight: f64,
}

/// The artists behind the active seeds, heaviest first.
#[must_use]
pub fn seed_artists(seeds: &[SeedAlbum]) -> Vec<SeedArtist> {
    let mut by_key: BTreeMap<String, SeedArtist> = BTreeMap::new();
    for seed in seeds.iter().filter(|s| !s.left_out) {
        let key = artist_key(&seed.album.artist);
        if key.is_empty() {
            continue;
        }
        let entry = by_key.entry(key.clone()).or_insert_with(|| SeedArtist {
            key,
            name: seed.album.artist.clone(),
            artist_id: seed.album.artist_id.clone(),
            weight: 0.0,
        });
        entry.weight += seed.weight;
    }
    let mut artists: Vec<SeedArtist> = by_key.into_values().collect();
    artists.sort_by(|a, b| b.weight.total_cmp(&a.weight).then_with(|| a.key.cmp(&b.key)));
    artists
}

/// Scores from one source, scaled so its best is 1.
#[must_use]
pub fn normalise(scores: &[f64]) -> Vec<f64> {
    let best = scores.iter().copied().fold(0.0_f64, f64::max);
    scores.iter().map(|s| if best > 0.0 { (s / best).clamp(0.0, 1.0) } else { 0.0 }).collect()
}

/// Similarity from a ranked list with no scores (Deezer's related artists): the first
/// is 1, the last close to 0.
#[must_use]
pub fn by_rank(count: usize) -> Vec<f64> {
    #[allow(clippy::cast_precision_loss, reason = "list positions")]
    (0..count).map(|i| 1.0 - i as f64 / count as f64).collect()
}

/// How one seed artist relates to one candidate artist, per source (each 0..1).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Link {
    pub listenbrainz: Option<f64>,
    pub deezer: Option<f64>,
}

impl Link {
    /// The similarity that counts: the mean of both sources times [`AGREEMENT`] when
    /// they agree, one source alone only from [`ALONE_AT_LEAST`] up, else nothing.
    #[must_use]
    pub fn similarity(self) -> Option<f64> {
        match (self.listenbrainz, self.deezer) {
            (Some(a), Some(b)) => Some(f64::midpoint(a, b) * AGREEMENT),
            (Some(x), None) | (None, Some(x)) if x >= ALONE_AT_LEAST => Some(x),
            _ => None,
        }
    }
}

/// An artist like some of the seed artists.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Candidate {
    pub name: String,
    pub deezer_id: Option<u64>,
    pub mbid: Option<String>,
    /// Deezer fans, as a stand-in for listeners.
    pub fans: Option<u64>,
    /// By seed artist key.
    pub links: BTreeMap<String, Link>,
}

/// One source's similar artists for one seed artist, already normalised.
#[derive(Debug, Clone, PartialEq)]
pub struct Similar {
    pub name: String,
    pub similarity: f64,
    pub deezer_id: Option<u64>,
    pub mbid: Option<String>,
    pub fans: Option<u64>,
}

/// Which service said two artists are alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    ListenBrainz,
    Deezer,
}

/// Put every source's similar artists together by artist, leaving out the seed
/// artists themselves (their albums go to "more from").
pub fn gather<S: std::hash::BuildHasher>(
    candidates: &mut BTreeMap<String, Candidate>,
    seed: &str,
    source: Source,
    similar: Vec<Similar>,
    seeds: &HashSet<String, S>,
) {
    for s in similar {
        let key = artist_key(&s.name);
        if key.is_empty() || seeds.contains(&key) {
            continue;
        }
        let c = candidates.entry(key).or_insert_with(|| Candidate { name: s.name.clone(), ..Candidate::default() });
        c.deezer_id = c.deezer_id.or(s.deezer_id);
        c.mbid = c.mbid.take().or(s.mbid);
        c.fans = c.fans.or(s.fans);
        let link = c.links.entry(seed.to_owned()).or_default();
        let slot = match source {
            Source::ListenBrainz => &mut link.listenbrainz,
            Source::Deezer => &mut link.deezer,
        };
        *slot = Some(slot.map_or(s.similarity, |old: f64| old.max(s.similarity)));
    }
}

/// How much each active seed album gives a candidate artist:
/// `seed weight × similarity of the seed's artist`, nothing for untrusted links.
#[must_use]
pub fn contributions(candidate: &Candidate, seeds: &[SeedAlbum]) -> Vec<(String, f64)> {
    seeds
        .iter()
        .filter(|s| !s.left_out)
        .filter_map(|s| {
            let similarity = candidate.links.get(&artist_key(&s.album.artist))?.similarity()?;
            Some((s.album.key.clone(), s.weight * similarity))
        })
        .collect()
}

/// A candidate artist's score before their albums: the sum of [`contributions`],
/// lowered for each dismissal of their albums.
#[must_use]
pub fn artist_score(candidate: &Candidate, seeds: &[SeedAlbum], penalties: &Penalties) -> f64 {
    contributions(candidate, seeds).iter().map(|(_, c)| c).sum::<f64>() * penalties.artist(&artist_key(&candidate.name))
}

/// An album on Deezer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumOption {
    pub deezer_id: u64,
    pub artist: String,
    pub title: String,
    pub year: Option<u16>,
    pub cover: Option<String>,
    pub record_type: String,
    pub fans: Option<u64>,
}

/// Words in a title that mean it isn't a studio album.
const NOT_STUDIO: &[&str] = &[
    "live",
    "unplugged",
    "in concert",
    "greatest hits",
    "best of",
    "the best",
    "collection",
    "anthology",
    "essential",
    "hits",
    "remix",
    "remixes",
    "remixed",
    "reworked",
    "soundtrack",
    "original score",
    "motion picture",
    "ost",
    "music from",
    "ep",
    "single",
    "singles",
    "b sides",
    "b-sides",
    "rarities",
    "demos",
    "karaoke",
    "instrumentals",
    "acoustic versions",
];

/// Whether an album is a studio album: an `album` on Deezer whose title doesn't say
/// live, compilation, remixes, soundtrack, EP or single.
#[must_use]
pub fn studio(title: &str, record_type: &str) -> bool {
    if !record_type.eq_ignore_ascii_case("album") {
        return false;
    }
    let words: String =
        title.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { ' ' }).collect();
    let words: Vec<&str> = words.split_whitespace().collect();
    let joined = format!(" {} ", words.join(" "));
    !NOT_STUDIO.iter().any(|w| joined.contains(&format!(" {w} ")))
}

/// A title without its bracketed edition ("Untrue (Deluxe Edition)" → "untrue").
#[must_use]
pub fn base_title(title: &str) -> String {
    let cut = title.find(['(', '[']).map_or(title, |i| &title[..i]);
    let cut = cut.split(" - ").next().unwrap_or(cut);
    let base = normalize(cut);
    if base.is_empty() { normalize(title) } else { base }
}

/// Albums someone already has or is getting, and picks they dismissed.
#[derive(Debug, Clone, Default)]
pub struct Owned {
    /// `artist key \u{1f} base title`, from the library, hunts, requests and the wishlist.
    pub albums: HashSet<String>,
    pub deezer_ids: HashSet<u64>,
    /// Wishlist searches, normalised: an album is taken when one names its artist and title.
    pub searches: Vec<String>,
    /// Pick ids.
    pub dismissed: HashSet<String>,
}

/// The key [`Owned::albums`] holds for an album.
#[must_use]
pub fn album_key(artist: &str, title: &str) -> String {
    format!("{}\u{1f}{}", artist_key(artist), base_title(title))
}

impl Owned {
    pub fn add(&mut self, artist: &str, title: &str) {
        self.albums.insert(album_key(artist, title));
    }

    /// Whether `album` should be left out.
    #[must_use]
    pub fn has(&self, album: &AlbumOption) -> bool {
        if self.dismissed.contains(&pick_id(album.deezer_id)) || self.deezer_ids.contains(&album.deezer_id) {
            return true;
        }
        if self.albums.contains(&album_key(&album.artist, &album.title)) {
            return true;
        }
        let (artist, title) = (artist_key(&album.artist), base_title(&album.title));
        !artist.is_empty()
            && !title.is_empty()
            && self.searches.iter().any(|s| s.contains(&artist) && s.contains(&title))
    }
}

/// A pick's stable id.
#[must_use]
pub fn pick_id(deezer_id: u64) -> String {
    format!("deezer:{deezer_id}")
}

/// An album with its score and the seeds behind it.
#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    pub album: AlbumOption,
    pub score: f64,
    /// Seed keys with what each gave, most first.
    pub because: Vec<(String, f64)>,
    pub more_from: bool,
}

impl Scored {
    /// The seed this pick owes most to.
    #[must_use]
    pub fn primary(&self) -> Option<&str> {
        self.because.first().map(|(k, _)| k.as_str())
    }

    /// The one or two seeds worth naming: the strongest, and the next when it gave at
    /// least half as much.
    #[must_use]
    pub fn named_seeds(&self) -> Vec<String> {
        let mut out: Vec<String> = self.because.iter().take(1).map(|(k, _)| k.clone()).collect();
        if let (Some((_, first)), Some((key, second))) = (self.because.first(), self.because.get(1))
            && *second >= first / 2.0
        {
            out.push(key.clone());
        }
        out
    }
}

/// How much an album's place in its artist's catalogue counts: their best known
/// (most fans on Deezer) is 1.
#[must_use]
pub fn catalogue_factor(rank: usize) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "a small list position")]
    let rank = rank as f64;
    1.0 / (1.0 + 0.25 * rank)
}

/// The mild penalty for very popular artists: divide by `1 + 0.1·ln(1 + listeners)`.
#[must_use]
pub fn popularity_penalty(listeners: Option<u64>) -> f64 {
    #[allow(clippy::cast_precision_loss, reason = "fan counts; precision doesn't matter")]
    listeners.map_or(1.0, |l| 1.0 + 0.1 * (l as f64).ln_1p())
}

/// Studio albums an artist has that the person doesn't, best known first.
#[must_use]
pub fn wanted_albums(albums: &[AlbumOption], owned: &Owned) -> Vec<AlbumOption> {
    let mut studio_albums: Vec<AlbumOption> =
        albums.iter().filter(|a| studio(&a.title, &a.record_type)).cloned().collect();
    studio_albums.sort_by(|a, b| b.fans.unwrap_or(0).cmp(&a.fans.unwrap_or(0)).then(a.deezer_id.cmp(&b.deezer_id)));
    // Editions of one album are one album: the best known stands for it, and having
    // (or dismissing) any edition leaves them all out.
    let taken: HashSet<String> = studio_albums.iter().filter(|a| owned.has(a)).map(|a| base_title(&a.title)).collect();
    let mut seen = HashSet::new();
    studio_albums
        .into_iter()
        .filter(|a| !taken.contains(&base_title(&a.title)) && seen.insert(base_title(&a.title)))
        .collect()
}

/// Score a candidate artist's albums: artist score × catalogue factor ÷ popularity
/// penalty. Each album keeps the seeds it came from.
#[must_use]
pub fn score_similar(
    candidate: &Candidate,
    albums: &[AlbumOption],
    seeds: &[SeedAlbum],
    penalties: &Penalties,
    owned: &Owned,
) -> Vec<Scored> {
    let mut because = contributions(candidate, seeds);
    because.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let base = artist_score(candidate, seeds, penalties) / popularity_penalty(candidate.fans);
    if base <= 0.0 {
        return Vec::new();
    }
    wanted_albums(albums, owned)
        .into_iter()
        .enumerate()
        .map(|(rank, album)| Scored {
            album,
            score: base * catalogue_factor(rank),
            because: because.clone(),
            more_from: false,
        })
        .collect()
}

/// Score albums by an artist the person already plays: their seeds' weight ×
/// catalogue factor. The seeds are that artist's albums.
#[must_use]
pub fn score_more_from(
    artist: &SeedArtist,
    albums: &[AlbumOption],
    seeds: &[SeedAlbum],
    penalties: &Penalties,
    owned: &Owned,
) -> Vec<Scored> {
    let mut because: Vec<(String, f64)> = seeds
        .iter()
        .filter(|s| !s.left_out && artist_key(&s.album.artist) == artist.key)
        .map(|s| (s.album.key.clone(), s.weight))
        .collect();
    because.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let base = artist.weight * penalties.artist(&artist.key);
    wanted_albums(albums, owned)
        .into_iter()
        .enumerate()
        .map(|(rank, album)| Scored {
            album,
            score: base * catalogue_factor(rank),
            because: because.clone(),
            more_from: true,
        })
        .collect()
}

/// Choose picks, MMR-style: best first, at most [`PER_ARTIST`] per artist, each
/// further pick from the same seed counting a little less so rows spread out.
/// At most `limit` in all, of which at most `more_from_limit` are "more from".
#[must_use]
pub fn choose(mut scored: Vec<Scored>, limit: usize, more_from_limit: usize) -> Vec<Scored> {
    scored.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.album.deezer_id.cmp(&b.album.deezer_id)));
    let mut chosen: Vec<Scored> = Vec::new();
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    let mut per_seed: HashMap<String, i32> = HashMap::new();
    let mut ids = HashSet::new();
    let mut titles = HashSet::new();
    let mut more_from = 0;
    while chosen.len() < limit {
        let allowed = |s: &Scored| {
            per_artist.get(&artist_key(&s.album.artist)).copied().unwrap_or(0) < PER_ARTIST
                && !ids.contains(&s.album.deezer_id)
                && !titles.contains(&album_key(&s.album.artist, &s.album.title))
                && (!s.more_from || more_from < more_from_limit)
        };
        let adjusted = |s: &Scored| {
            let same = s.primary().map_or(0, |k| per_seed.get(k).copied().unwrap_or(0));
            s.score * SAME_SEED.powi(same)
        };
        let Some(best) = scored
            .iter()
            .enumerate()
            .filter(|(_, s)| allowed(s))
            .max_by(|(_, a), (_, b)| {
                adjusted(a).total_cmp(&adjusted(b)).then(b.album.deezer_id.cmp(&a.album.deezer_id))
            })
            .map(|(i, _)| i)
        else {
            break;
        };
        let pick = scored.swap_remove(best);
        *per_artist.entry(artist_key(&pick.album.artist)).or_default() += 1;
        if let Some(seed) = pick.primary() {
            *per_seed.entry(seed.to_owned()).or_default() += 1;
        }
        ids.insert(pick.album.deezer_id);
        titles.insert(album_key(&pick.album.artist, &pick.album.title));
        more_from += usize::from(pick.more_from);
        chosen.push(pick);
    }
    chosen
}

/// How chosen picks are laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub hero: Option<Scored>,
    /// "Because you play" rows: seed key and picks, heaviest seed first.
    pub because: Vec<(String, Vec<Scored>)>,
    pub more_from: Vec<Scored>,
}

/// The best similar pick is the hero; the rest go in a row for the seed they owe
/// most to, or the next seed when that row would be too short. Rows shorter than
/// [`MIN_ROW`] aren't shown.
#[must_use]
pub fn lay_out(chosen: Vec<Scored>, seeds: &[SeedAlbum]) -> Layout {
    let (more_from, mut similar): (Vec<Scored>, Vec<Scored>) = chosen.into_iter().partition(|s| s.more_from);
    similar.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.album.deezer_id.cmp(&b.album.deezer_id)));
    let hero = (!similar.is_empty()).then(|| similar.remove(0));
    let mut rows: HashMap<String, Vec<Scored>> = HashMap::new();
    for pick in &similar {
        if let Some(seed) = pick.primary() {
            rows.entry(seed.to_owned()).or_default().push(pick.clone());
        }
    }
    // Picks alone in their row move to the next seed they came from, if that row is
    // being shown.
    let short: Vec<String> = rows.iter().filter(|(_, p)| p.len() < MIN_ROW).map(|(k, _)| k.clone()).collect();
    for key in short {
        let Some(picks) = rows.remove(&key) else { continue };
        for pick in picks {
            let next =
                pick.because.iter().skip(1).map(|(k, _)| k).find(|k| rows.get(*k).is_some_and(|r| r.len() >= MIN_ROW));
            if let Some(next) = next.cloned() {
                rows.entry(next).or_default().push(pick);
            }
        }
    }
    let order: Vec<&str> = seeds.iter().map(|s| s.album.key.as_str()).collect();
    let mut because: Vec<(String, Vec<Scored>)> = rows.into_iter().filter(|(_, p)| p.len() >= MIN_ROW).collect();
    because.sort_by_key(|(k, _)| order.iter().position(|o| o == k).unwrap_or(usize::MAX));
    for (_, picks) in &mut because {
        picks.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.album.deezer_id.cmp(&b.album.deezer_id)));
    }
    let mut more_from = more_from;
    more_from.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.album.deezer_id.cmp(&b.album.deezer_id)));
    Layout { hero, because, more_from }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const DAYS: u64 = 86_400;

    fn played(key: &str, artist: &str, plays: u32, days_ago: u64) -> PlayedAlbum {
        PlayedAlbum {
            key: key.into(),
            artist: artist.into(),
            artist_id: None,
            album: format!("{key} album"),
            plays,
            last_played: Some(NOW - days_ago * DAYS),
            starred: false,
            rating: 0,
            cover: None,
        }
    }

    fn album(id: u64, artist: &str, title: &str, fans: u64) -> AlbumOption {
        AlbumOption {
            deezer_id: id,
            artist: artist.into(),
            title: title.into(),
            year: None,
            cover: None,
            record_type: "album".into(),
            fans: Some(fans),
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn seed(key: &str, artist: &str, weight: f64) -> SeedAlbum {
        SeedAlbum { album: played(key, artist, 10, 0), weight, left_out: false }
    }

    fn candidate(name: &str, links: &[(&str, Link)]) -> Candidate {
        Candidate {
            name: name.into(),
            links: links.iter().map(|(k, l)| (artist_key(k), *l)).collect(),
            ..Candidate::default()
        }
    }

    const BOTH: Link = Link { listenbrainz: Some(1.0), deezer: Some(1.0) };

    #[test]
    fn library_seeds_keep_their_order_and_never_need_plays() {
        let albums: Vec<PlayedAlbum> =
            ["starred", "rated", "newest", "starred"].iter().map(|k| played(k, "Burial", 0, 0)).collect();
        let left_out: HashSet<String> = HashSet::from(["rated".to_owned()]);
        let seeds = library_seeds(&albums, &left_out, &Penalties::default());
        let keys: Vec<&str> = seeds.iter().map(|s| s.album.key.as_str()).collect();
        assert_eq!(keys, ["starred", "rated", "newest"], "each once, in order");
        assert!(seeds.iter().all(|s| s.weight > 0.0));
        assert!(seeds[1].left_out && !seeds[0].left_out);
    }

    #[test]
    fn weight_grows_with_plays_and_fades_with_time() {
        let fresh = played("a", "Burial", 20, 0);
        assert!(close(seed_weight(&fresh, NOW), 21f64.ln()));
        let old = played("a", "Burial", 20, 90);
        assert!(close(seed_weight(&old, NOW), 21f64.ln() * (-1f64).exp()), "one e-fold every 90 days");
        assert!(seed_weight(&played("a", "Burial", 40, 0), NOW) > seed_weight(&fresh, NOW));
        assert!(close(seed_weight(&played("a", "Burial", 0, 0), NOW), 0.0), "never played, not loved");
    }

    #[test]
    fn stars_and_ratings_boost() {
        let base = seed_weight(&played("a", "Burial", 20, 0), NOW);
        let starred = PlayedAlbum { starred: true, ..played("a", "Burial", 20, 0) };
        let rated = PlayedAlbum { rating: 5, ..played("a", "Burial", 20, 0) };
        let both = PlayedAlbum { starred: true, rating: 4, ..played("a", "Burial", 20, 0) };
        let meh = PlayedAlbum { rating: 3, ..played("a", "Burial", 20, 0) };
        assert!(close(seed_weight(&starred, NOW), base * 1.5));
        assert!(close(seed_weight(&rated, NOW), base * 1.3));
        assert!(close(seed_weight(&both, NOW), base * 1.5 * 1.3));
        assert!(close(seed_weight(&meh, NOW), base));
        let loved_unplayed = PlayedAlbum { starred: true, ..played("a", "Burial", 0, 0) };
        assert!(seed_weight(&loved_unplayed, NOW) > 0.0, "counts as one play");
    }

    #[test]
    fn keeps_the_top_25_and_shows_left_out_ones() {
        let albums: Vec<PlayedAlbum> = (0..40).map(|i| played(&format!("a{i:02}"), "X", 100 - i, 0)).collect();
        let left_out: HashSet<String> = ["a00".to_owned()].into();
        let seeds = seeds(&albums, NOW, &left_out, &Penalties::default());
        assert_eq!(seeds.iter().filter(|s| !s.left_out).count(), SEEDS);
        assert_eq!(seeds.len(), SEEDS + 1);
        assert!(seeds[0].left_out && seeds[0].album.key == "a00");
        assert_eq!(seeds.last().unwrap().album.key, "a25");
    }

    #[test]
    fn seeds_roll_up_to_artists() {
        let seeds = vec![
            seed("a", "Burial", 2.0),
            seed("b", "The Burial", 1.0),
            seed("c", "Four Tet", 2.5),
            SeedAlbum { left_out: true, ..seed("d", "Jon Hopkins", 9.0) },
        ];
        let artists = seed_artists(&seeds);
        assert_eq!(artists.len(), 2, "left-out seeds don't count");
        assert_eq!((artists[0].key.as_str(), artists[0].weight), ("burial", 3.0));
        assert_eq!(artists[1].name, "Four Tet");
    }

    #[test]
    fn scores_normalise_per_source() {
        assert_eq!(normalise(&[50.0, 25.0, 0.0]), vec![1.0, 0.5, 0.0]);
        assert_eq!(normalise(&[0.0]), vec![0.0]);
        assert_eq!(by_rank(4), vec![1.0, 0.75, 0.5, 0.25]);
    }

    #[test]
    fn one_source_needs_point_8_and_both_agreeing_get_a_bonus() {
        assert_eq!(Link { listenbrainz: Some(0.79), deezer: None }.similarity(), None);
        assert_eq!(Link { listenbrainz: None, deezer: Some(0.5) }.similarity(), None);
        assert_eq!(Link { listenbrainz: Some(0.8), deezer: None }.similarity(), Some(0.8));
        assert_eq!(Link { listenbrainz: None, deezer: Some(0.9) }.similarity(), Some(0.9));
        let both = Link { listenbrainz: Some(0.4), deezer: Some(0.6) }.similarity().unwrap();
        assert!(close(both, 0.5 * AGREEMENT), "agreement is trusted even when each is low");
        assert_eq!(Link::default().similarity(), None);
    }

    #[test]
    fn gathering_merges_sources_and_skips_seed_artists() {
        let mut candidates = BTreeMap::new();
        let seeds: HashSet<String> = ["burial".to_owned(), "fourtet".to_owned()].into();
        let similar =
            |name: &str, s: f64| Similar { name: name.into(), similarity: s, deezer_id: None, mbid: None, fans: None };
        gather(
            &mut candidates,
            "burial",
            Source::ListenBrainz,
            vec![similar("Kode9", 1.0), similar("Four Tet", 0.9)],
            &seeds,
        );
        gather(
            &mut candidates,
            "burial",
            Source::Deezer,
            vec![Similar { deezer_id: Some(7), ..similar("Kode9", 0.5) }],
            &seeds,
        );
        assert_eq!(candidates.len(), 1, "Four Tet is already played");
        let kode9 = &candidates["kode9"];
        assert_eq!(kode9.deezer_id, Some(7));
        assert_eq!(kode9.links["burial"], Link { listenbrainz: Some(1.0), deezer: Some(0.5) });
    }

    #[test]
    fn score_sums_seed_weight_times_similarity() {
        let seeds =
            vec![seed("untrue", "Burial", 2.0), seed("kindred", "Burial", 1.0), seed("rounds", "Four Tet", 3.0)];
        let c = candidate("Kode9", &[("Burial", BOTH), ("Four Tet", Link { listenbrainz: Some(0.9), deezer: None })]);
        let expected = 2.0 * AGREEMENT + 1.0 * AGREEMENT + 3.0 * 0.9;
        assert!(close(artist_score(&c, &seeds, &Penalties::default()), expected));
        let weak = candidate("Nobody", &[("Burial", Link { listenbrainz: Some(0.7), deezer: None })]);
        assert!(close(artist_score(&weak, &seeds, &Penalties::default()), 0.0), "untrusted link gives nothing");
    }

    #[test]
    fn studio_albums_only() {
        assert!(studio("Untrue", "album"));
        assert!(studio("Liverpool Sound", "album"), "'live' inside a word is fine");
        assert!(!studio("Untrue", "single"));
        assert!(!studio("Untrue", "ep"));
        assert!(!studio("Untrue", "compile"));
        for title in [
            "Live at Brixton",
            "Rival Dealer EP",
            "Greatest Hits",
            "The Best of Burial",
            "Untrue (Remixes)",
            "Blade Runner (Original Motion Picture Soundtrack)",
            "Singles 1990-2000",
            "MTV Unplugged",
        ] {
            assert!(!studio(title, "album"), "{title}");
        }
    }

    #[test]
    fn library_hunts_wishlist_and_dismissed_albums_are_left_out() {
        let mut owned = Owned::default();
        owned.add("The Burial", "Untrue");
        owned.deezer_ids.insert(9);
        owned.dismissed.insert(pick_id(8));
        owned.searches.push(normalize("kode9 memories of the future flac"));
        assert!(owned.has(&album(1, "Burial", "Untrue (Deluxe Edition)", 0)), "any edition counts");
        assert!(owned.has(&album(9, "Someone", "Hunted", 0)), "being hunted");
        assert!(owned.has(&album(8, "Someone", "Dismissed", 0)));
        assert!(owned.has(&album(2, "Kode9", "Memories of the Future", 0)), "on the wishlist");
        assert!(!owned.has(&album(3, "Burial", "Kindred", 0)));
        assert!(!owned.has(&album(4, "Kode9", "Nothing", 0)));

        let albums = vec![
            album(1, "Burial", "Untrue", 100),
            album(5, "Burial", "Untrue (Deluxe)", 5),
            album(3, "Burial", "Burial", 50),
            AlbumOption { record_type: "single".into(), ..album(6, "Burial", "Rival Dealer", 80) },
            album(7, "Burial", "Burial (Remastered)", 10),
        ];
        let wanted = wanted_albums(&albums, &owned);
        let ids: Vec<u64> = wanted.iter().map(|a| a.deezer_id).collect();
        assert_eq!(ids, vec![3], "owned editions, singles and other editions are gone");
    }

    fn scored(id: u64, artist: &str, score: f64, seeds: &[&str]) -> Scored {
        Scored {
            album: album(id, artist, &format!("Album {id}"), 0),
            score,
            because: seeds
                .iter()
                .enumerate()
                .map(|(i, k)| ((*k).to_owned(), 10.0 - f64::from(u32::try_from(i).unwrap())))
                .collect(),
            more_from: false,
        }
    }

    #[test]
    fn at_most_two_per_artist() {
        let all: Vec<Scored> = (0..6)
            .map(|i| scored(i, "Kode9", 10.0 - f64::from(u32::try_from(i).unwrap()), &["s"]))
            .chain([scored(10, "Other", 1.0, &["s"])])
            .collect();
        let chosen = choose(all, 25, 0);
        assert_eq!(chosen.iter().filter(|s| s.album.artist == "Kode9").count(), PER_ARTIST);
        assert_eq!(chosen.len(), 3);
    }

    #[test]
    fn picks_spread_across_seeds() {
        // Seed "a" has the strongest picks, but after a few, "b"'s get a turn.
        let mut all = Vec::new();
        for i in 0..8 {
            all.push(scored(i, &format!("A{i}"), 10.0 - f64::from(u32::try_from(i).unwrap()) * 0.1, &["a"]));
            all.push(scored(100 + i, &format!("B{i}"), 7.0 - f64::from(u32::try_from(i).unwrap()) * 0.1, &["b"]));
        }
        let chosen = choose(all, 6, 0);
        let from_b = chosen.iter().filter(|s| s.primary() == Some("b")).count();
        assert!(from_b >= 2, "{from_b} of 6 from the second seed");
        assert_eq!(chosen[0].album.deezer_id, 0, "the very best still leads");
    }

    #[test]
    fn more_from_is_capped_and_total_limited() {
        let mut all: Vec<Scored> =
            (0..10).map(|i| Scored { more_from: true, ..scored(i, &format!("M{i}"), 100.0, &["s"]) }).collect();
        all.extend((0..40).map(|i| scored(100 + i, &format!("S{i}"), 1.0, &["s"])));
        let chosen = choose(all, PICKS, MORE_FROM);
        assert_eq!(chosen.len(), PICKS);
        assert_eq!(chosen.iter().filter(|s| s.more_from).count(), MORE_FROM);
    }

    #[test]
    fn dismissals_lower_the_artist_and_the_seeds() {
        let seeds_in = vec![played("untrue", "Burial", 20, 0), played("rounds", "Four Tet", 20, 0)];
        let mut penalties = Penalties::default();
        let before = seeds(&seeds_in, NOW, &HashSet::new(), &penalties);
        penalties.seeds.insert("untrue".into(), 1);
        penalties.artists.insert("kode9".into(), 2);
        let after = seeds(&seeds_in, NOW, &HashSet::new(), &penalties);
        let weight = |s: &[SeedAlbum], k: &str| s.iter().find(|x| x.album.key == k).unwrap().weight;
        assert!(close(weight(&after, "untrue"), weight(&before, "untrue") * 0.8));
        assert!(close(weight(&after, "rounds"), weight(&before, "rounds")));

        let c = candidate("Kode9", &[("Burial", BOTH)]);
        let plain = artist_score(&c, &before, &Penalties::default());
        assert!(close(artist_score(&c, &before, &penalties), plain * 0.25), "halved per dismissal");
    }

    #[test]
    fn because_names_one_or_two_seeds() {
        let one = Scored { because: vec![("a".into(), 10.0), ("b".into(), 4.0)], ..scored(1, "X", 1.0, &[]) };
        assert_eq!(one.named_seeds(), vec!["a"]);
        let two = Scored {
            because: vec![("a".into(), 10.0), ("b".into(), 6.0), ("c".into(), 6.0)],
            ..scored(1, "X", 1.0, &[])
        };
        assert_eq!(two.named_seeds(), vec!["a", "b"]);
    }

    #[test]
    fn layout_has_a_hero_and_rows_per_seed() {
        let seeds = vec![seed("a", "A", 3.0), seed("b", "B", 2.0), seed("c", "C", 1.0)];
        let chosen = vec![
            scored(1, "X1", 9.0, &["a"]),
            scored(2, "X2", 8.0, &["b"]),
            scored(3, "X3", 7.0, &["a"]),
            scored(4, "X4", 6.0, &["b"]),
            scored(5, "X5", 5.0, &["a"]),
            scored(6, "X6", 4.0, &["c", "a"]),
            Scored { more_from: true, ..scored(7, "A", 3.0, &["a"]) },
        ];
        let layout = lay_out(chosen, &seeds);
        assert_eq!(layout.hero.unwrap().album.deezer_id, 1);
        let rows: Vec<(&str, Vec<u64>)> =
            layout.because.iter().map(|(k, p)| (k.as_str(), p.iter().map(|s| s.album.deezer_id).collect())).collect();
        assert_eq!(rows, vec![("a", vec![3, 5, 6]), ("b", vec![2, 4])], "c's lone pick joins a's row");
        assert_eq!(layout.more_from.len(), 1);
    }

    #[test]
    fn popularity_penalty_is_mild() {
        assert!(close(popularity_penalty(None), 1.0));
        let huge = popularity_penalty(Some(10_000_000));
        assert!(huge > 2.5 && huge < 2.7, "{huge}");
        assert!(catalogue_factor(0) > catalogue_factor(3));
    }
}

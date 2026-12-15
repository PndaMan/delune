import Foundation

/// The demo's music: real albums with their real tracklists, so screens look like they will with a
/// real library. Covers are drawn (`DemoCovers`), never fetched.
struct DemoAlbum: Sendable {
    var artist: String
    var title: String
    var year: Int
    var tracks: [String]
    /// Rough track lengths in seconds, cycled.
    var lengths: [Int] = [214, 263, 187, 301, 242, 228, 276, 199]

    var cover: String { DemoCovers.address(artist: artist, album: title) }
    var seconds: [Int] { tracks.indices.map { lengths[$0 % lengths.count] } }
    var folderTitle: String { "\(year) - \(title)" }
}

enum DemoCatalogue {
    static let okComputer = DemoAlbum(
        artist: "Radiohead", title: "OK Computer", year: 1997,
        tracks: ["Airbag", "Paranoid Android", "Subterranean Homesick Alien", "Exit Music (For a Film)", "Let Down",
                 "Karma Police", "Fitter Happier", "Electioneering", "Climbing Up the Walls", "No Surprises",
                 "Lucky", "The Tourist"],
        lengths: [284, 383, 267, 264, 299, 261, 117, 230, 285, 228, 259, 324])

    static let beTheCowboy = DemoAlbum(
        artist: "Mitski", title: "Be the Cowboy", year: 2018,
        tracks: ["Geyser", "Why Didn't You Stop Me?", "Old Friend", "A Pearl", "Lonesome Love", "Remember My Name",
                 "Me and My Husband", "Come into the Water", "Nobody", "Pink in the Night", "A Horse Named Cold Air",
                 "Washing Machine Heart", "Blue Light", "Two Slow Dancers"],
        lengths: [143, 141, 112, 155, 110, 135, 137, 71, 193, 136, 109, 128, 125, 237])

    static let rounds = DemoAlbum(
        artist: "Four Tet", title: "Rounds", year: 2003,
        tracks: ["Hands", "She Moves She", "As Serious as Your Life", "My Angel Rocks Back and Forth", "Spirit Fingers",
                 "Unspoken", "Chia", "Slow Jam", "Everything Is Alright", "And They All Look Broken Hearted"])

    static let desire = DemoAlbum(
        artist: "Caroline Polachek", title: "Desire, I Want to Turn Into You", year: 2023,
        tracks: ["Welcome to My Island", "Pretty in Possible", "Bunny Is a Rider", "Sunset", "Crude Drawing of an Angel",
                 "I Believe", "Fly to You", "Blood and Butter", "Hopedrunk Everasking", "Butterfly Net", "Smoke",
                 "Billions"])

    static let punisher = DemoAlbum(
        artist: "Phoebe Bridgers", title: "Punisher", year: 2020,
        tracks: ["DVD Menu", "Garden Song", "Kyoto", "Punisher", "Halloween", "Chinese Satellite", "Moon Song",
                 "Savior Complex", "ICU", "Graceland Too", "I Know the End"])

    static let untrue = DemoAlbum(
        artist: "Burial", title: "Untrue", year: 2007,
        tracks: ["Untitled", "Archangel", "Near Dark", "Ghost Hardware", "Endorphin", "Etched Headplate",
                 "In McDonalds", "Untrue", "Shell of Light", "Dog Shelter", "Homeless", "UK", "Raver"])

    static let musicHasTheRight = DemoAlbum(
        artist: "Boards of Canada", title: "Music Has the Right to Children", year: 1998,
        tracks: ["Wildlife Analysis", "An Eagle in Your Mind", "The Color of the Fire", "Telephasic Workshop",
                 "Triangles & Rhombuses", "Sixtyten", "Turquoise Hexagon Sun", "Kaini Industries", "Bocuma",
                 "Roygbiv", "Rue the Whirl", "Aquarius", "Olson", "Pete Standing Alone", "Smokes Quantity",
                 "Open the Light", "One Very Important Thought"])

    static let jubilee = DemoAlbum(
        artist: "Japanese Breakfast", title: "Jubilee", year: 2021,
        tracks: ["Paprika", "Be Sweet", "Kokomo, IN", "Slide Tackle", "Posing in Bondage", "Sit", "Savage Good Boy",
                 "In Hell", "Tactics", "Posing for Cars"])

    static let kidA = DemoAlbum(
        artist: "Radiohead", title: "Kid A", year: 2000,
        tracks: ["Everything in Its Right Place", "Kid A", "The National Anthem", "How to Disappear Completely",
                 "Treefingers", "Optimistic", "In Limbo", "Idioteque", "Morning Bell", "Motion Picture Soundtrack"])

    static let inRainbows = DemoAlbum(
        artist: "Radiohead", title: "In Rainbows", year: 2007,
        tracks: ["15 Step", "Bodysnatchers", "Nude", "Weird Fishes/Arpeggi", "All I Need", "Faust Arp", "Reckoner",
                 "House of Cards", "Jigsaw Falling into Place", "Videotape"])

    static let dragon = DemoAlbum(
        artist: "Big Thief", title: "Dragon New Mountain I Believe in You", year: 2022,
        tracks: ["Change", "Time Escaping", "Spud Infinity", "Certainty", "Dragon New Mountain", "Sparrow",
                 "Little Things", "Heavy Bend", "Flower of Blood", "Blurred View", "Red Moon", "No Reason"])

    static let sable = DemoAlbum(
        artist: "Bon Iver", title: "SABLE, fABLE", year: 2025,
        tracks: ["THINGS BEHIND THINGS BEHIND THINGS", "S P E Y S I D E", "AWARDS SEASON", "Short Story",
                 "Everything Is Peaceful Love", "Walk Home", "Day One", "From", "I'll Be There", "If Only I Could Wait",
                 "There's a Rhythmn", "Au Revoir"])

    static let all: [DemoAlbum] = [
        okComputer, beTheCowboy, rounds, desire, punisher, untrue, musicHasTheRight, jubilee, kidA, inRainbows,
        dragon, sable,
    ]

    /// The album a search is most likely after; OK Computer when nothing matches.
    static func best(for query: String) -> DemoAlbum {
        let words = query.lowercased().split(separator: " ").map(String.init)
        guard !words.isEmpty else { return okComputer }
        let scored = all.map { album -> (DemoAlbum, Int) in
            let haystack = "\(album.artist) \(album.title)".lowercased()
            return (album, words.filter { haystack.contains($0) }.count)
        }
        let best = scored.max { $0.1 < $1.1 }
        return (best?.1 ?? 0) > 0 ? best!.0 : okComputer
    }

    /// Other albums by the same artist, then everything else that shares a word.
    static func related(to query: String) -> [DemoAlbum] {
        let top = best(for: query)
        let words = query.lowercased().split(separator: " ").map(String.init)
        let others = all.filter { album in
            album.title != top.title
                && (album.artist == top.artist || words.contains { "\(album.artist) \(album.title)".lowercased().contains($0) })
        }
        return [top] + others
    }
}

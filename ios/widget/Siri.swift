// What Siri and the Shortcuts app can ask of the player besides Resume.swift: playlists by their
// names, liked songs, and pause. Compiled into the app only, so a copy without the widgets has it all.
import AppIntents
import Foundation

/// The playlists to choose from, as src/ui/car/widget.rs last said. Kept by the app itself, not
/// in the App Group: they're there before the player starts, and in a copy that has no group.
enum Playlists {
    struct Named: Codable, Equatable {
        var id: String
        var title: String
    }

    private static let key = "SiriPlaylists"
    static let liked = "LM"

    static var all: [Named] {
        UserDefaults.standard.data(forKey: key).flatMap { try? JSONDecoder().decode([Named].self, from: $0) } ?? []
    }

    static func save(_ json: Data) {
        guard let new = try? JSONDecoder().decode([Named].self, from: json), new != all else { return }
        UserDefaults.standard.set(json, forKey: key)
        NSLog("aeri: siri: %d playlists", new.count)
        AeriShortcuts.updateAppShortcutParameters()
    }
}

@_cdecl("aeri_siri_playlists") public func aeriSiriPlaylists(_ json: UnsafePointer<CChar>) {
    Playlists.save(Data(bytes: json, count: strlen(json)))
}

struct PlaylistEntity: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Playlist"
    static let defaultQuery = PlaylistQuery()

    let id: String
    let title: String

    var displayRepresentation: DisplayRepresentation {
        // Nobody says an emoji: the name without them is another way to ask for it.
        let said = PlaylistQuery.said(title)
        let other: [LocalizedStringResource] = said.isEmpty || said == title ? [] : ["\(said)"]
        return DisplayRepresentation(title: "\(title)", subtitle: nil, image: .init(systemName: id == Playlists.liked ? "heart.fill" : "music.note.list"), synonyms: other)
    }
}

struct PlaylistQuery: EntityStringQuery {
    /// How many names Siri learns: each is multiplied by the phrases below, and iOS takes 1,000 in all.
    private static let learned = 150

    /// `title` as it's said: letters and digits, one space between words.
    static func said(_ title: String) -> String {
        let kept = title.unicodeScalars.map { s in
            CharacterSet.alphanumerics.contains(s) || CharacterSet.nonBaseCharacters.contains(s) || "'’&".unicodeScalars.contains(s) ? Character(s) : " "
        }
        return String(kept).split(separator: " ").joined(separator: " ")
    }

    func entities(for ids: [String]) async throws -> [PlaylistEntity] {
        let all = Playlists.all
        // One no longer listed (a mix, or out of the library) may still play: a shortcut keeps it.
        return ids.map { id in PlaylistEntity(id: id, title: all.first { $0.id == id }?.title ?? "Playlist") }
    }

    func entities(matching text: String) async throws -> [PlaylistEntity] {
        let options: String.CompareOptions = [.caseInsensitive, .diacriticInsensitive, .widthInsensitive]
        let wanted = Self.said(text)
        let found = Playlists.all.filter { $0.title.range(of: text, options: options) != nil || (!wanted.isEmpty && Self.said($0.title).range(of: wanted, options: options) != nil) }
        // The very name before those that only have it in them.
        let exact = { (p: Playlists.Named) in Self.said(p.title).compare(wanted, options: options) == .orderedSame }
        return (found.filter(exact) + found.filter { !exact($0) }).map { PlaylistEntity(id: $0.id, title: $0.title) }
    }

    func suggestedEntities() async throws -> [PlaylistEntity] {
        Playlists.all.prefix(Self.learned).map { PlaylistEntity(id: $0.id, title: $0.title) }
    }
}

struct StartPlaylist: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Play a Playlist"
    static let description = IntentDescription("Plays a playlist or your liked songs, in order or shuffled. In an automation for the car, turn on Wait for the Car.")
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: "Playlist", requestValueDialog: "Which playlist?") var playlist: PlaylistEntity
    @Parameter(title: "Order", default: .setting) var order: PlayOrder
    @Parameter(title: "Wait for the Car", description: "Waits a few seconds for the car to take over the sound.", default: false) var inCar: Bool

    static var parameterSummary: some ParameterSummary {
        Summary("Play \(\.$playlist)") {
            \.$order
            \.$inCar
        }
    }

    func perform() async throws -> some IntentResult {
        if inCar { await Route.leavesPhone(within: 5) }
        try await Player.start(playlist.id, order)
        return .result()
    }
}

/// Of its own, so it can be asked for in one sentence.
struct ShufflePlaylist: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Shuffle a Playlist"
    static let description = IntentDescription("Plays a playlist or your liked songs in a mixed order.")
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: "Playlist", requestValueDialog: "Which playlist?") var playlist: PlaylistEntity

    static var parameterSummary: some ParameterSummary { Summary("Shuffle \(\.$playlist)") }

    func perform() async throws -> some IntentResult {
        try await Player.start(playlist.id, .shuffled)
        return .result()
    }
}

struct PlayLiked: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Play Liked Songs"
    static let description = IntentDescription("Plays the songs you liked, in order or shuffled.")
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: "Order", default: .setting) var order: PlayOrder

    static var parameterSummary: some ParameterSummary { Summary("Play liked songs") { \.$order } }

    func perform() async throws -> some IntentResult {
        try await Player.start(Playlists.liked, order)
        return .result()
    }
}

/// Unlike `TogglePlayback` it never starts the music.
struct PauseMusic: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Pause Music"
    static let description = IntentDescription("Pauses the music. Does nothing if it's paused already.")
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    func perform() async throws -> some IntentResult {
        await Player.send("\"Pause\"")
        return .result()
    }
}

enum StartError: Error, CustomLocalizedStringResourceConvertible {
    case signedOut, failed

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .signedOut: "Sign in to YouTube Music in the app first, to play your liked songs."
        case .failed: "The playlist couldn’t start. Check the internet connection and try again."
        }
    }
}

extension Player {
    /// A `List` event of src/ui/car.rs.
    private struct Start: Encodable {
        struct List: Encodable {
            var id: String
            var order: String?
        }
        var List: List
    }

    static func start(_ id: String, _ order: PlayOrder) async throws {
        let event = Start(List: .init(id: id, order: order == .setting ? nil : order.rawValue))
        guard let json = try? JSONEncoder().encode(event) else { return }
        await send(String(decoding: json, as: UTF8.self))
        if id == Playlists.liked, !canPlayLiked { throw StartError.signedOut }
        if !(await plays(within: 3)) { throw StartError.failed }
    }
}

/// What works by voice with nothing to set up. Each phrase must have the app's name in it: that
/// it's called ytm-ios, or one of the easier names in Info.plist (INAlternativeAppNames).
struct AeriShortcuts: AppShortcutsProvider {
    static let shortcutTileColor: ShortcutTileColor = .red

    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: StartPlaylist(),
            phrases: [
                "Play \(\.$playlist) in \(.applicationName)",
                "Play \(\.$playlist) on \(.applicationName)",
                "Play my \(\.$playlist) playlist in \(.applicationName)",
                "Play my playlist in \(.applicationName)",
                "Play a playlist in \(.applicationName)",
            ],
            shortTitle: "Play a Playlist", systemImageName: "music.note.list")
        AppShortcut(
            intent: ShufflePlaylist(),
            phrases: [
                "Shuffle \(\.$playlist) in \(.applicationName)",
                "Shuffle \(\.$playlist) on \(.applicationName)",
                "Shuffle my playlist in \(.applicationName)",
            ],
            shortTitle: "Shuffle a Playlist", systemImageName: "shuffle")
        AppShortcut(
            intent: PlayLiked(),
            phrases: [
                "Play my liked songs in \(.applicationName)",
                "Play my liked songs on \(.applicationName)",
                "Play liked songs in \(.applicationName)",
                "Play my likes in \(.applicationName)",
            ],
            shortTitle: "Play Liked Songs", systemImageName: "heart.fill")
        AppShortcut(
            intent: ResumeMusic(),
            phrases: [
                "Resume \(.applicationName)",
                "Play \(.applicationName)",
                "Resume my music in \(.applicationName)",
                "Play music in \(.applicationName)",
            ],
            shortTitle: "Resume Music", systemImageName: "play.fill")
        AppShortcut(
            intent: PauseMusic(),
            phrases: ["Pause \(.applicationName)", "Pause the music in \(.applicationName)", "Stop \(.applicationName)"],
            shortTitle: "Pause Music", systemImageName: "pause.fill")
        AppShortcut(
            intent: NextSong(),
            phrases: ["Skip this song in \(.applicationName)", "Next song in \(.applicationName)", "Skip in \(.applicationName)"],
            shortTitle: "Next Song", systemImageName: "forward.fill")
        AppShortcut(
            intent: PreviousSong(),
            phrases: ["Previous song in \(.applicationName)", "Go back a song in \(.applicationName)"],
            shortTitle: "Previous Song", systemImageName: "backward.fill")
    }
}

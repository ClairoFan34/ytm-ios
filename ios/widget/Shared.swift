// What the app and its widgets share: the folder between them, what's playing, and the
// buttons' intents. Compiled into both.
import AppIntents
import CryptoKit
import Foundation

/// What the widgets show, as src/ui/car/widget.rs makes it.
struct WidgetState: Codable, Equatable {
    struct Playlist: Codable, Equatable {
        var title: String
        var cover: String?
        /// Drawn in place of a cover: Liked Music's heart.
        var symbol: String?
        /// A `Tap` of src/ui/car.rs, as JSON.
        var tap: String
    }

    var title = ""
    var artist = ""
    var cover: String?
    var playing = false
    var playlists: [Playlist] = []
    /// The `Tap` that plays Liked Music. None signed out.
    var liked: String?

    var covers: [String] { ([cover] + playlists.map(\.cover)).compactMap { $0 } }
}

/// The folder the app writes to and the widgets read from.
enum Shared {
    /// The App Group. Whoever signs the app (AltStore, Sideloadly, Xcode) gives it a name of
    /// their own, so it's looked up: first in what AltStore and SideStore write down, then in
    /// the provisioning profile, then as it was built. The first that opens is it.
    static let folder: URL? = {
        let info = Bundle.main.infoDictionary ?? [:]
        let built = info["AeriAppGroup"] as? String
        // With several, the one made from ours.
        let ours = { (groups: [String]) in groups.filter { g in built.map(g.contains) ?? false } + groups }
        let names = ours(info["ALTAppGroups"] as? [String] ?? []) + ours(profileGroups()) + [built].compactMap { $0 }
        return names.lazy.compactMap { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: $0) }
            .first { (try? FileManager.default.contentsOfDirectory(atPath: $0.path)) != nil }
    }()

    /// The groups in the provisioning profile: a property list inside a signed envelope.
    private static func profileGroups() -> [String] {
        guard let url = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
              let data = try? Data(contentsOf: url),
              let from = data.range(of: Data("<?xml".utf8)),
              let to = data.range(of: Data("</plist>".utf8), in: from.lowerBound..<data.endIndex),
              let plist = try? PropertyListSerialization.propertyList(from: data[from.lowerBound..<to.upperBound], format: nil) as? [String: Any],
              let rights = plist["Entitlements"] as? [String: Any]
        else { return [] }
        return rights["com.apple.security.application-groups"] as? [String] ?? []
    }

    static var stateFile: URL? { folder?.appendingPathComponent("widget.json") }
    static var coversFolder: URL? { folder?.appendingPathComponent("covers", isDirectory: true) }

    static func coverFile(_ uri: String) -> URL? {
        let name = SHA256.hash(data: Data(uri.utf8)).prefix(12).map { String(format: "%02x", $0) }.joined()
        return coversFolder?.appendingPathComponent(name + ".jpg")
    }

    static func read() -> WidgetState? {
        guard let file = stateFile, let data = try? Data(contentsOf: file) else { return nil }
        return try? JSONDecoder().decode(WidgetState.self, from: data)
    }
}

/// What a lock screen button does if the system opens the app for it instead of running it.
enum Opens: String {
    case toggle, liked

    var url: URL { URL(string: "aeri://widget/\(rawValue)")! }
}

// ---- The buttons ----
// As `AudioPlaybackIntent`s they run in the app, which the system starts in the background
// if it has to, and work on a locked phone. A widget in a car can't open its app, so there's
// a button for everything.

struct TogglePlayback: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Play or Pause"
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    func perform() async throws -> some IntentResult {
        await send("\"Toggle\"")
        return .result()
    }
}

struct NextSong: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Next Song"
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    func perform() async throws -> some IntentResult {
        await send("\"Next\"")
        return .result()
    }
}

struct PreviousSong: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Previous Song"
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    func perform() async throws -> some IntentResult {
        await send("\"Previous\"")
        return .result()
    }
}

/// How a tapped playlist starts: `WidgetOrder` of src/ui/car/widget.rs, by the same names, and
/// `setting` for the one picked in the app.
enum PlayOrder: String, AppEnum {
    case setting, app, shuffled, ordered

    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Order"
    static let caseDisplayRepresentations: [PlayOrder: DisplayRepresentation] = [
        .setting: "Use the App’s Setting", .app: "Follow the App’s Shuffle", .shuffled: "Shuffled", .ordered: "In Order",
    ]
}

struct PlayPlaylist: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Play Playlist"
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    // Its parameter means nothing to a person making a shortcut.
    static let isDiscoverable = false
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: "Playlist") var tap: String
    /// A `PlayOrder`. None from a widget drawn before there was a choice.
    @Parameter(title: "Order") var order: String?

    init() {}
    init(tap: String, order: PlayOrder = .setting) {
        self.tap = tap
        self.order = order.rawValue
    }

    /// The `Event` for a tap on a playlist.
    static func event(_ tap: String, _ order: PlayOrder = .setting) -> String {
        order == .setting ? "{\"Widget\":{\"tap\":\(tap)}}" : "{\"Widget\":{\"tap\":\(tap),\"order\":\"\(order.rawValue)\"}}"
    }

    func perform() async throws -> some IntentResult {
        await send(Self.event(tap, order.flatMap(PlayOrder.init) ?? .setting))
        return .result()
    }
}

/// An `Event` of src/ui/car.rs, as JSON.
private func send(_ event: String) async {
    #if AERI_APP
    await Player.send(event)
    #else
    // Only the app can play.
    NSLog("aeri: a widget's button ran outside the app")
    #endif
}

// The widgets: what's playing with its buttons, and Liked Music with the playlists played
// last. The small ones iOS 26 and later also show on a car's screen, CarPlay app or not:
// everything they do is a button, as a car can't open the app from a widget.
import AppIntents
import SwiftUI
import UIKit
import WidgetKit

@main struct Widgets: WidgetBundle {
    var body: some Widget {
        NowPlayingWidget()
        PlaylistsWidget()
        LikedMusicWidget()
        if #available(iOS 18.0, *) { PlayControl() }
    }
}

/// The app's own name, whatever it's called.
private let appName: String = {
    let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent()
    let name = { (b: Bundle?) in b?.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String }
    return name(Bundle(url: app)) ?? name(.main) ?? "ytm-ios"
}()

struct Entry: TimelineEntry {
    var date = Date.now
    var state: WidgetState?
    var shared = true
    var covers: [String: UIImage] = [:]
    /// The Playlists widget's own choice.
    var order = PlayOrder.setting

    /// `shows`: the covers that are drawn. A widget has little memory.
    static func now(_ shows: (WidgetState) -> [String?]) -> Entry {
        var entry = Entry(state: Shared.read(), shared: Shared.folder != nil)
        for uri in (entry.state.map(shows) ?? []).compactMap({ $0 }) {
            if let file = Shared.coverFile(uri), let image = UIImage(contentsOfFile: file.path) { entry.covers[uri] = image }
        }
        return entry
    }

    /// The song playing or paused, if there's one.
    var song: WidgetState? { state.flatMap { $0.title.isEmpty ? nil : $0 } }

    /// Said in place of songs or playlists when there are none.
    func hint(_ nothing: String) -> String {
        if !shared { return "Can’t show songs: \(appName) was signed without App Groups" }
        return state == nil ? "Open \(appName) once to start" : nothing
    }
}

/// The app says when something changed; nothing changes by itself.
struct Provider: TimelineProvider {
    /// Which covers its widget draws at a size.
    var shows: (WidgetState, WidgetFamily) -> [String?] = { _, _ in [] }

    private func now(_ context: Context) -> Entry { .now { shows($0, context.family) } }
    func placeholder(in context: Context) -> Entry { Entry() }
    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) { completion(now(context)) }
    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [now(context)], policy: .never))
    }
}

// ---- Parts ----

/// Pictures, not shapes: a tinted home screen keeps a picture's colors, and turns everything
/// else into one color, which would hide a title on its strip.
private enum Drawn {
    /// Behind a tile's title: dark at the bottom.
    static let shade = gradient([UIColor(white: 0, alpha: 0), UIColor(white: 0, alpha: 0.75), UIColor(white: 0, alpha: 0.85)], diagonal: false)
    static let liked = gradient([UIColor(red: 1, green: 0.27, blue: 0.42, alpha: 1), UIColor(red: 0.55, green: 0.12, blue: 0.62, alpha: 1)], diagonal: true)

    private static func gradient(_ colors: [UIColor], diagonal: Bool) -> UIImage {
        let size = CGSize(width: 60, height: 60)
        return UIGraphicsImageRenderer(size: size).image { c in
            let made = CGGradient(colorsSpace: nil, colors: colors.map(\.cgColor) as CFArray, locations: nil)!
            c.cgContext.drawLinearGradient(made, start: .zero, end: CGPoint(x: diagonal ? size.width : 0, y: size.height), options: [])
        }
    }
}

private extension Image {
    /// Keeps its colors on a tinted home screen.
    @ViewBuilder func keepsColors() -> some View {
        if #available(iOS 18.0, *) { widgetAccentedRenderingMode(.fullColor) } else { self }
    }
}

private struct Cover: View {
    let image: UIImage?

    var body: some View {
        Color.gray.opacity(0.25)
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().keepsColors().scaledToFill()
                } else {
                    Image(systemName: "music.note").font(.title3).foregroundStyle(.secondary)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

private struct Hint: View {
    let text: String

    var body: some View {
        Text(text).font(.caption).foregroundStyle(.secondary).multilineTextAlignment(.center).minimumScaleFactor(0.7)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Previous, play or pause, and next.
private struct Buttons: View {
    let playing: Bool

    var body: some View {
        HStack(spacing: 0) {
            button(PreviousSong(), "backward.fill", "Previous", .body)
            button(TogglePlayback(), playing ? "pause.fill" : "play.fill", playing ? "Pause" : "Play", .title2)
            button(NextSong(), "forward.fill", "Next", .body)
        }
        .widgetAccentable()
    }

    private func button(_ intent: some AppIntent, _ symbol: String, _ name: String, _ size: Font) -> some View {
        Button(intent: intent) {
            Image(systemName: symbol).font(size).frame(maxWidth: .infinity, maxHeight: .infinity).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
    }
}

// ---- Now Playing ----

struct NowPlayingWidget: Widget {
    private let provider = Provider { state, family in
        switch family {
        case .systemSmall, .systemMedium: [state.cover]
        default: []
        }
    }

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "NowPlaying", provider: provider) { entry in
            NowPlayingView(entry: entry).containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("Now Playing")
        .description("The song playing, with play and skip.")
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryRectangular, .accessoryCircular])
    }
}

private struct NowPlayingView: View {
    @Environment(\.widgetFamily) private var family
    let entry: Entry

    private var playing: Bool { entry.song?.playing == true }
    private var cover: Cover { Cover(image: entry.song?.cover.flatMap { entry.covers[$0] }) }
    private let nothing = "Play a song or playlist in \(appName)"

    var body: some View {
        switch family {
        case .accessoryCircular: circle
        case .accessoryRectangular: line
        case .systemMedium: medium
        default: small
        }
    }

    private var small: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let song = entry.song {
                cover.aspectRatio(1, contentMode: .fit)
                VStack(alignment: .leading, spacing: 0) {
                    Text(song.title).font(.footnote.weight(.semibold)).widgetAccentable()
                    Text(song.artist).font(.caption2).foregroundStyle(.secondary)
                }
                .lineLimit(1)
            } else {
                Hint(text: entry.hint(nothing))
            }
            Buttons(playing: playing).frame(height: 34)
        }
    }

    private var medium: some View {
        HStack(spacing: 14) {
            cover.aspectRatio(1, contentMode: .fit)
            VStack(alignment: .leading, spacing: 2) {
                if let song = entry.song {
                    Text(song.title).font(.headline).lineLimit(2).widgetAccentable()
                    Text(song.artist).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
                    Spacer(minLength: 4)
                } else {
                    Hint(text: entry.hint(nothing))
                }
                Buttons(playing: playing).frame(height: 44)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    // A tap beside the button opens the app, and does no more: no `Opens` here.
    private var line: some View {
        HStack(spacing: 6) {
            if let song = entry.song {
                VStack(alignment: .leading, spacing: 0) {
                    Text(song.title).font(.headline).lineLimit(song.artist.isEmpty ? 3 : 2).widgetAccentable()
                    Text(song.artist).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Button(intent: TogglePlayback()) {
                    ZStack {
                        AccessoryWidgetBackground()
                        Image(systemName: playing ? "pause.fill" : "play.fill").font(.body)
                    }
                    .frame(width: 38, height: 38).clipShape(Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(playing ? "Pause" : "Play")
            } else {
                Hint(text: entry.hint(nothing))
            }
        }
    }

    /// Goes on with the song, and with none plays Liked Music.
    @ViewBuilder private var circle: some View {
        if entry.song == nil, let liked = entry.state?.liked {
            Button(intent: PlayPlaylist(tap: liked)) { Round(symbol: "play.fill") }
                .buttonStyle(.plain).accessibilityLabel("Play liked songs").widgetURL(Opens.liked.url)
        } else {
            Button(intent: TogglePlayback()) { Round(symbol: playing ? "pause.fill" : "play.fill") }
                .buttonStyle(.plain).accessibilityLabel(playing ? "Pause" : "Play").widgetURL(Opens.toggle.url)
        }
    }
}

private struct Round: View {
    let symbol: String

    var body: some View {
        ZStack {
            AccessoryWidgetBackground()
            Image(systemName: symbol).font(.title2).widgetAccentable()
        }
        .clipShape(Circle())
        .contentShape(Circle())
    }
}

// ---- Liked Music ----

struct LikedMusicWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "LikedMusic", provider: Provider()) { entry in
            LikedMusicView(entry: entry).containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("Liked Songs")
        .description("Plays the songs you liked.")
        .supportedFamilies([.accessoryCircular])
    }
}

private struct LikedMusicView: View {
    let entry: Entry

    var body: some View {
        if let liked = entry.state?.liked {
            Button(intent: PlayPlaylist(tap: liked)) { Round(symbol: "heart.fill") }
                .buttonStyle(.plain).accessibilityLabel("Play liked songs").widgetURL(Opens.liked.url)
        } else {
            // Signed out: a tap opens the app.
            Round(symbol: "heart").accessibilityLabel("Sign in to \(appName) for your liked songs")
        }
    }
}

// ---- Playlists ----

/// Its Edit Widget.
struct PlaylistsOptions: WidgetConfigurationIntent {
    static let title: LocalizedStringResource = "Playlists"
    static let description = IntentDescription("How a playlist you tap starts.")

    @Parameter(title: "Play", default: .setting) var order: PlayOrder
}

struct PlaylistsProvider: AppIntentTimelineProvider {
    private func now(_ options: PlaylistsOptions, _ context: Context) -> Entry {
        var entry = Entry.now { $0.playlists.prefix(PlaylistsView.columns(context.family) * 2).map(\.cover) }
        entry.order = options.order
        return entry
    }
    func placeholder(in context: Context) -> Entry { Entry() }
    func snapshot(for options: PlaylistsOptions, in context: Context) async -> Entry { now(options, context) }
    func timeline(for options: PlaylistsOptions, in context: Context) async -> Timeline<Entry> {
        Timeline(entries: [now(options, context)], policy: .never)
    }
}

struct PlaylistsWidget: Widget {
    var body: some WidgetConfiguration {
        // Its kind is the one it had before it could be edited, so those already placed stay.
        AppIntentConfiguration(kind: "Playlists", intent: PlaylistsOptions.self, provider: PlaylistsProvider()) { entry in
            PlaylistsView(entry: entry).containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("Playlists")
        .description("Your liked songs and the playlists you played last. Tap one to play it.")
        .supportedFamilies([.systemSmall, .systemMedium])
    }
}

private struct PlaylistsView: View {
    @Environment(\.widgetFamily) private var family
    let entry: Entry

    static func columns(_ family: WidgetFamily) -> Int { family == .systemMedium ? 4 : 2 }

    var body: some View {
        let columns = Self.columns(family)
        let lists = Array((entry.state?.playlists ?? []).prefix(columns * 2))
        if lists.isEmpty {
            Hint(text: entry.hint("Playlists you play show here"))
        } else {
            Grid(horizontalSpacing: 8, verticalSpacing: 8) {
                ForEach(0..<2, id: \.self) { row in
                    GridRow {
                        ForEach(0..<columns, id: \.self) { column in
                            let at = row * columns + column
                            if at < lists.count { tile(lists[at]) } else { Color.clear }
                        }
                    }
                }
            }
        }
    }

    private func tile(_ list: WidgetState.Playlist) -> some View {
        Button(intent: PlayPlaylist(tap: list.tap, order: entry.order)) {
            Group {
                if list.symbol != nil {
                    Image(uiImage: Drawn.liked).resizable().keepsColors()
                } else {
                    Cover(image: list.cover.flatMap { entry.covers[$0] })
                }
            }
            .overlay(alignment: .bottom) { Image(uiImage: Drawn.shade).resizable().keepsColors().frame(height: 38) }
            .overlay {
                if let symbol = list.symbol { Image(systemName: symbol).font(.title3).foregroundStyle(.white).padding(.bottom, 18) }
            }
            .overlay(alignment: .bottom) {
                Text(list.title).font(.system(size: 9, weight: .semibold)).lineLimit(2).multilineTextAlignment(.center)
                    .foregroundStyle(.white).padding(.horizontal, 4).padding(.bottom, 4)
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(list.title)
    }
}

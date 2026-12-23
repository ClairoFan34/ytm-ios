// The widgets: what's playing with its buttons, and a few playlists to start. Small ones,
// which iOS 26 and later also show on a car's screen, CarPlay app or not.
import AppIntents
import SwiftUI
import UIKit
import WidgetKit

@main struct Widgets: WidgetBundle {
    var body: some Widget {
        NowPlayingWidget()
        PlaylistsWidget()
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

    static func now() -> Entry {
        var entry = Entry(state: Shared.read(), shared: Shared.folder != nil)
        for uri in entry.state?.covers ?? [] {
            if let file = Shared.coverFile(uri), let image = UIImage(contentsOfFile: file.path) { entry.covers[uri] = image }
        }
        return entry
    }

    /// Said in place of songs or playlists when there are none.
    func hint(_ nothing: String) -> String {
        if !shared { return "Can’t show songs: \(appName) was signed without App Groups" }
        return state == nil ? "Open \(appName) once to start" : nothing
    }
}

/// The app says when something changed; nothing changes by itself.
struct Provider: TimelineProvider {
    func placeholder(in context: Context) -> Entry { Entry() }
    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) { completion(.now()) }
    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        completion(Timeline(entries: [.now()], policy: .never))
    }
}

private struct Cover: View {
    let image: UIImage?

    var body: some View {
        Color.gray.opacity(0.25)
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().widgetAccentedRenderingModeIfAny().scaledToFill()
                } else {
                    Image(systemName: "music.note").font(.title3).foregroundStyle(.secondary)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

private extension Image {
    /// A cover keeps its colors on a tinted home screen.
    @ViewBuilder func widgetAccentedRenderingModeIfAny() -> some View {
        if #available(iOS 18.0, *) { widgetAccentedRenderingMode(.fullColor) } else { self }
    }
}

private struct Hint: View {
    let text: String

    var body: some View {
        Text(text).font(.caption).foregroundStyle(.secondary).multilineTextAlignment(.center).minimumScaleFactor(0.7)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

// ---- Now Playing ----

struct NowPlayingWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "NowPlaying", provider: Provider()) { entry in
            NowPlayingView(entry: entry).containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("Now Playing")
        .description("The song playing, with play and skip.")
        .supportedFamilies([.systemSmall])
    }
}

private struct NowPlayingView: View {
    let entry: Entry

    private var song: WidgetState? { entry.state.flatMap { $0.title.isEmpty ? nil : $0 } }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let song {
                Cover(image: song.cover.flatMap { entry.covers[$0] }).aspectRatio(1, contentMode: .fit)
                VStack(alignment: .leading, spacing: 0) {
                    Text(song.title).font(.footnote.weight(.semibold))
                    Text(song.artist).font(.caption2).foregroundStyle(.secondary)
                }
                .lineLimit(1)
            } else {
                Hint(text: entry.hint("Play a song or playlist in \(appName)"))
            }
            HStack(spacing: 0) {
                button(PreviousSong(), "backward.fill", "Previous", .body)
                button(TogglePlayback(), song?.playing == true ? "pause.fill" : "play.fill", song?.playing == true ? "Pause" : "Play", .title2)
                button(NextSong(), "forward.fill", "Next", .body)
            }
            .frame(height: 34)
        }
    }

    private func button(_ intent: some AppIntent, _ symbol: String, _ name: String, _ size: Font) -> some View {
        Button(intent: intent) {
            Image(systemName: symbol).font(size).frame(maxWidth: .infinity, maxHeight: .infinity).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
    }
}

// ---- Playlists ----

struct PlaylistsWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "Playlists", provider: Provider()) { entry in
            PlaylistsView(entry: entry).containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("Playlists")
        .description("Tap a playlist from your library to play it.")
        .supportedFamilies([.systemSmall])
    }
}

private struct PlaylistsView: View {
    let entry: Entry

    var body: some View {
        let lists = Array((entry.state?.playlists ?? []).prefix(4))
        if lists.isEmpty {
            Hint(text: entry.hint("Playlists from your library show here"))
        } else {
            Grid(horizontalSpacing: 8, verticalSpacing: 8) {
                ForEach(0..<2) { row in
                    GridRow {
                        ForEach(0..<2) { column in
                            let at = row * 2 + column
                            if at < lists.count { tile(lists[at]) } else { Color.clear }
                        }
                    }
                }
            }
        }
    }

    private func tile(_ list: WidgetState.Playlist) -> some View {
        Button(intent: PlayPlaylist(tap: list.tap)) {
            let image = list.cover.flatMap { entry.covers[$0] }
            Cover(image: image).overlay(alignment: .bottom) {
                Text(list.title).font(.system(size: 9, weight: .semibold)).lineLimit(1).padding(.horizontal, 4).padding(.vertical, 2)
                    .frame(maxWidth: .infinity).background(.black.opacity(0.55)).foregroundStyle(.white)
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(list.title)
    }
}

// The app's side of its widgets: writes down what they show, and hands their buttons to
// src/ui/car.rs, starting the app's player first if the system has only just launched it.
import Foundation
import UIKit
import WidgetKit

@_silgen_name("aeri_car_event") private func aeri_car_event(_ event: UnsafePointer<CChar>)
@_silgen_name("aeri_background_time") private func aeri_background_time()

@MainActor enum Player {
    /// What src/ui/car/widget.rs says of itself besides the state.
    struct Progress: Decodable {
        /// How many events it has done.
        var done = 0
        /// Something asked for is still loading.
        var busy = false
    }

    static var progress: Progress?
    private static var state: WidgetState?
    private static var watching = false

    static var hasSong: Bool { state?.title.isEmpty == false }
    static var canPlayLiked: Bool { state?.liked != nil }
    static var isPlaying: Bool { state?.playing == true }

    /// Does `event`, and returns once it shows: the widgets are drawn again right after.
    static func send(_ event: String) async {
        NSLog("aeri: widget: %@%@", event, progress == nil ? " (starting)" : "")
        aeri_background_time()
        // Launched for this, the app has no window coming up to start it (vendor/winit).
        if progress == nil { NotificationCenter.default.post(name: Notification.Name("AeriStart"), object: nil) }
        let before = progress?.done ?? 0
        event.withCString(aeri_car_event)
        // The system gives an intent about 30 s.
        let limit = Date.now.addingTimeInterval(20)
        while Date.now < limit {
            try? await Task.sleep(for: .milliseconds(100))
            guard let now = progress, now.done > before, !now.busy else { continue }
            // The player answers a moment later than the app does.
            try? await Task.sleep(for: .milliseconds(300))
            if progress?.busy == false { break }
        }
    }

    static func show(_ json: Data) {
        guard let next = try? JSONDecoder().decode(WidgetState.self, from: json) else { return }
        progress = try? JSONDecoder().decode(Progress.self, from: json)
        guard next != state else { return }
        state = next
        write(next)
        if !watching {
            watching = true
            // Swiped away, nothing plays any more.
            NotificationCenter.default.addObserver(forName: UIApplication.willTerminateNotification, object: nil, queue: .main) { _ in
                MainActor.assumeIsolated {
                    guard var last = state, last.playing else { return }
                    last.playing = false
                    write(last)
                }
            }
        }
    }

    private static func write(_ state: WidgetState) {
        guard let file = Shared.stateFile, let data = try? JSONEncoder().encode(state) else {
            NSLog("aeri: widget: no App Group to share with")
            return
        }
        do { try data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication]) } catch { NSLog("aeri: widget: %@", "\(error)") }
        // Covers shown before and not now.
        if let folder = Shared.coversFolder, let files = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil) {
            let used = Set(state.covers.compactMap { Shared.coverFile($0)?.lastPathComponent })
            for f in files where !used.contains(f.lastPathComponent) { try? FileManager.default.removeItem(at: f) }
        }
        WidgetCenter.shared.reloadAllTimelines()
        if #available(iOS 18.0, *) { ControlCenter.shared.reloadAllControls() }
    }

    /// Saved small: a widget has little memory.
    static func cover(_ uri: String, _ bytes: Data) {
        guard let file = Shared.coverFile(uri), let folder = Shared.coversFolder else { return }
        Task.detached(priority: .utility) {
            guard let image = UIImage(data: bytes), let small = await image.byPreparingThumbnail(ofSize: fill(image.size)), let jpeg = small.jpegData(compressionQuality: 0.85) else {
                return NSLog("aeri: widget: not a picture: %@", uri)
            }
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try jpeg.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            } catch { return NSLog("aeri: widget: %@", "\(error)") }
            WidgetCenter.shared.reloadAllTimelines()
        }
    }

    /// Its short side at 360 pixels.
    nonisolated private static func fill(_ size: CGSize) -> CGSize {
        let scale = min(1, 360 / max(1, min(size.width, size.height)))
        return CGSize(width: size.width * scale, height: size.height * scale)
    }
}

// ---- From src/ui/car/widget.rs, on the main thread ----

@_cdecl("aeri_widget_show") public func aeriWidgetShow(_ json: UnsafePointer<CChar>) {
    let data = Data(bytes: json, count: strlen(json))
    MainActor.assumeIsolated { Player.show(data) }
}

@_cdecl("aeri_widget_cover") public func aeriWidgetCover(_ uri: UnsafePointer<CChar>, _ bytes: UnsafePointer<UInt8>, _ len: Int) {
    let (uri, data) = (String(cString: uri), Data(bytes: bytes, count: len))
    MainActor.assumeIsolated { Player.cover(uri, data) }
}

/// The app was opened by a widget's `Opens` instead of its button being run: does the same.
/// Other apps and pages can open these links too, so there are only these two.
@_cdecl("aeri_widget_opened") public func aeriWidgetOpened(_ what: UnsafePointer<CChar>) {
    let event: String? = switch Opens(rawValue: String(cString: what)) {
    case .toggle: "\"Toggle\""
    case .liked: Shared.read()?.liked.map { PlayPlaylist.event($0) }
    case nil: nil
    }
    guard let event else { return }
    NSLog("aeri: widget: opened the app: %@", event)
    event.withCString(aeri_car_event)
}

/// Whether the widgets have this cover from before.
@_cdecl("aeri_widget_has_cover") public func aeriWidgetHasCover(_ uri: UnsafePointer<CChar>) -> Bool {
    Shared.coverFile(String(cString: uri)).map { FileManager.default.fileExists(atPath: $0.path) } ?? true
}

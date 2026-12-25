// What the Shortcuts app can do with the player beyond the widgets' buttons (Shared.swift): go
// on with the music, by itself when a car connects. Compiled into the app only.
import AppIntents
import AVFoundation
import Foundation

/// Unlike `TogglePlayback` it never pauses: music that's on already stays on.
struct ResumeMusic: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Resume Music"
    static let description = IntentDescription("Goes on with the last song where it stopped. Does nothing if music is playing already.")
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    func perform() async throws -> some IntentResult {
        try await Player.resume()
        return .result()
    }
}

/// For a "CarPlay connects" automation, which runs a moment before the car takes the sound.
struct ResumeInCar: AudioPlaybackIntent {
    static let title: LocalizedStringResource = "Resume Music in the Car"
    static let description = IntentDescription("Waits a few seconds for the car to take over the sound, then goes on with the last song. Made for an automation that runs when CarPlay connects.")
    static let authenticationPolicy = IntentAuthenticationPolicy.alwaysAllowed
    @available(iOS 27.0, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    func perform() async throws -> some IntentResult {
        await Route.leavesPhone(within: 5)
        try await Player.resume()
        return .result()
    }
}

enum Route {
    /// Returns once sound goes somewhere other than the phone's own speakers, or after `seconds`.
    static func leavesPhone(within seconds: TimeInterval) async {
        let limit = Date.now.addingTimeInterval(seconds)
        while Date.now < limit {
            let ports = AVAudioSession.sharedInstance().currentRoute.outputs.map(\.portType)
            if ports.contains(where: { $0 != .builtInSpeaker && $0 != .builtInReceiver }) { return }
            try? await Task.sleep(for: .milliseconds(200))
        }
        NSLog("aeri: widget: no car or headphones took the sound")
    }
}

/// Shortcuts shows these to the person.
enum ResumeError: Error, CustomLocalizedStringResourceConvertible {
    case nothing, failed

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .nothing: "There’s nothing to resume yet. Play a song in the app once."
        case .failed: "The music couldn’t start. Check the internet connection and try again."
        }
    }
}

extension Player {
    static func resume() async throws {
        await send("\"Play\"")
        if !hasSong { throw ResumeError.nothing }
        if !(await plays(within: 5)) { throw ResumeError.failed }
    }

    /// Whether it plays, by `seconds` from now at the latest: the sound can come well after the
    /// player said it's done, on a phone that just woke up.
    static func plays(within seconds: TimeInterval) async -> Bool {
        let limit = Date.now.addingTimeInterval(seconds)
        while !isPlaying, Date.now < limit { try? await Task.sleep(for: .milliseconds(100)) }
        return isPlaying
    }
}

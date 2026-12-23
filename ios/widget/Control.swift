// The play button for Control Center, the lock screen and the Action button (iOS 18 and later).
import AppIntents
import SwiftUI
import WidgetKit

@available(iOS 18.0, *) struct PlayControl: ControlWidget {
    struct Provider: ControlValueProvider {
        var previewValue: WidgetState? { nil }
        func currentValue() async throws -> WidgetState? { Shared.read() }
    }

    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "PlayPause", provider: Provider()) { state in
            // A button, not a switch: a switch asks for what it last showed, and does nothing
            // when that's out of date. This one always turns around what the player does now.
            ControlWidgetButton(action: TogglePlayback()) {
                let playing = state?.playing == true
                let song = state?.title ?? ""
                Label(song.isEmpty ? (playing ? "Pause" : "Play") : song, systemImage: playing ? "pause.fill" : "play.fill")
                    .controlWidgetActionHint(playing ? "Pause" : "Play")
            }
        }
        .displayName("Play or Pause")
        .description("Goes on with your music, or pauses it.")
    }
}

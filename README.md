# ytm-ios

An unofficial YouTube Music app for iPhone, built from [Aeri](https://github.com/grapedjuice/ytm-rs) (formerly ytm-rs) by [grapedjuice](https://github.com/grapedjuice) and contributors. Aeri is a desktop app; this is a modified version that runs on iOS.

**ytm-ios is not the official Aeri app, and it is not affiliated with or endorsed by Aeri's authors, YouTube or Google.** Please report iPhone problems [here](https://github.com/ClairoFan34/ytm-ios/issues), not to Aeri.

<table>
  <tr>
    <th width="33%">Now playing</th>
    <th width="33%">Artist page</th>
    <th width="33%">Now playing</th>
  </tr>
  <tr>
    <td><img src="docs/ios/now-playing.jpg" width="100%" alt="Now playing: Juna by Clairo"></td>
    <td><img src="docs/ios/artist.jpg" width="100%" alt="PinkPantheress's artist page"></td>
    <td><img src="docs/ios/underscores.jpg" width="100%" alt="Now playing: Music by underscores"></td>
  </tr>
</table>

## What it does

- A phone layout for Home, Explore, search, albums, artists and your library
- Synced lyrics, full screen
- A queue with swipes to play next or remove a song
- Car mode, with very large buttons for a mounted phone
- The usual iOS music controls in Control Center and on the Lock Screen (both downloads)
- Home Screen and Lock Screen widgets, and an extra play button for Control Center or the Action button (full download only)
- A Shortcuts action to resume music
- Downloads and an offline mode, with a page that shows and frees the space used
- Playlist folders, new releases from artists you follow, and a choice of app icons

<table>
  <tr>
    <th width="33%">Search</th>
    <th width="33%">Queue</th>
    <th width="33%">Album page</th>
  </tr>
  <tr>
    <td><img src="docs/ios/search.jpg" width="100%" alt="Search results for PinkPantheress"></td>
    <td><img src="docs/ios/queue.jpg" width="100%" alt="The queue after a Clairo song"></td>
    <td><img src="docs/ios/album.jpg" width="100%" alt="The album U by underscores"></td>
  </tr>
</table>

<p align="center">
  <strong>Car mode, held sideways</strong><br>
  <img src="docs/ios/car-mode.jpg" width="95%" alt="Car mode on its side, playing Slugs by Slow Pulp">
</p>

<p align="center">
  <strong>App icons to choose from</strong><br>
  <img src="docs/ios/icons.jpg" width="70%" alt="The app icons to choose from">
</p>

Screenshots are from the iOS Simulator. Album art and artist photos belong to their owners.

## Install

You need an iPhone on iOS 17 or later.

1. Download one of the two files from [Releases](https://github.com/ClairoFan34/ytm-ios/releases/latest):

   | Download | What you get | App IDs used |
   | --- | --- | --- |
   | `ytm-ios-full.ipa` | The app and its widgets. Pick this one if you're unsure, or use it in the car. | 2 |
   | `ytm-ios-small.ipa` | The app alone, without the Home Screen, Lock Screen and car widgets or the extra ytm-ios play button. | 1 |

   Both show the usual iOS music player, with the song, pause and skip, in Control Center and on the Lock Screen. The "extra ytm-ios play button" is a separate button you can add to Control Center (iOS 18 or later) or set on the Action button, and only the full download has it.

2. Sideload it with [AltStore](https://altstore.io), [SideStore](https://sidestore.io) or [Sideloadly](https://sideloadly.io), which sign it with your Apple ID. For the full one, keep the app extension, or the widgets will be missing.
3. To update, install the new version over the old one. Deleting the app removes your downloads.

With a free Apple ID, a sideloaded app stops opening after 7 days until it is refreshed.

## Status and limits

This is an early release, **mostly tested in the iOS Simulator only**. Much of it has not been checked on a real iPhone, including downloads surviving an update, offline mode on signal loss, widget buttons, automatic Shortcuts triggers and AirPlay. Features that need a signed-in account have had limited testing.

**CarPlay:** the app has its own CarPlay screens, but they most likely won't appear on a normally sideloaded copy, because Apple has to grant permission for CarPlay audio apps.

As an unofficial client, it can break when YouTube changes, and using it may go against YouTube's terms. Signing in keeps your Google session on the phone and gives the app access to your account, so consider a secondary account.

## Build from source

You need a Mac with Xcode and [Rust](https://rustup.rs).

```sh
rustup target add aarch64-apple-ios
ios/build.sh ipa
```

This makes `target/ios/ytm-ios-full.ipa` and `target/ios/ytm-ios-small.ipa`. `ios/build.sh sim` builds for the simulator.

## License and changes

[GPL-3.0](LICENSE), the same as Aeri. Original code is copyright its authors.

This version was modified from Aeri 0.5.0 in December 2026: an iOS port with a phone interface and the features above. The history of this repository shows each change. The other documents here, such as `PRIVACY.md` and `CONTRIBUTING.md`, come from Aeri and describe the desktop app.

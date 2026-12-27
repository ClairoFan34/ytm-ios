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

- A phone layout for Home, Explore, search, albums, artists and your library, upright or sideways. Hold a cover to open its menu
- Menus and dialogs slide up from the bottom and close with a swipe down
- Playlists and albums show their songs without scrolling; pull down to sort or find in a playlist
- Continue a playlist or album where you left it, with the same song, position, queue and shuffle
- Now playing with like, comments and Save under the song, and Up next, Lyrics and Related along the bottom. Swipe sideways between the lyrics, the cover and the queue
- Synced lyrics, full screen, and a few lines shared as a picture. Japanese romanization and a second translation language
- Speed & effects in Now playing's ⋯ menu: slowed, daycore, nightcore, sped up, bass boost and reverb, remembered per song if you like
- Radio chips above Up next, such as Popular, Discover and Deep cuts
- Recap: your listening stats, a full-screen story and picture cards to share (the last chip in Library)
- Hide an artist, Not interested, charts by country, and Shuffle and More on Listen again
- An optional waveform seek bar and audio quality beside the song name (Settings, Appearance), and an option to hide cover art
- Live streams, and DNS over HTTPS
- Aeri Link: move music between your iPhone and Aeri on your computer, and control either one from the other
- A queue you can drag to reorder, with swipes to play next or remove a song. Your own playlists can be reordered the same way
- Car mode, with very large buttons for a mounted phone
- The usual iOS music controls in Control Center and on the Lock Screen (both downloads)
- Siri and Shortcuts: play a playlist by name (in order or shuffled) or your liked songs, pause, resume and skip (both downloads)
- Home Screen and Lock Screen widgets, and an extra play button for Control Center or the Action button (full download only)
- On mobile data, a song loads about two minutes ahead instead of all at once
- Downloads and an offline mode, with a page that shows and frees the space used
- Add to playlist shows a check on playlists that already have the song, with Add anyway if you add it again
- Playlist folders, pins for Listen again, new releases from artists you follow, and a choice of app icons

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
  <strong>Now playing, held sideways</strong><br>
  <img src="docs/ios/sideways.jpg" width="95%" alt="Now playing on its side: Juna by Clairo">
</p>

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

### Install and update from a source

Add a source once and you don't need to download files by hand. Each app has its own link.

| Where | Link to add | What it installs |
| --- | --- | --- |
| [SideStore](https://sidestore.io) or [AltStore](https://altstore.io) | `https://raw.githubusercontent.com/ClairoFan34/ytm-ios/main/sidestore.json` | The full app, with widgets |
| [LiveContainer](https://github.com/LiveContainer/LiveContainer) | `https://raw.githubusercontent.com/ClairoFan34/ytm-ios/main/livecontainer.json` | The small app, without widgets |

**SideStore**

1. Open **Sources**, tap **+**, paste the SideStore link and add it.
2. Install ytm-ios from that source. If SideStore asks about app extensions, **keep** them, or the widgets will be missing.
3. If you already have ytm-ios, install from the source over it, without deleting it, so your downloads stay. SideStore only offers updates for a copy it installed from the source.
4. Later versions show up as updates in **My Apps**.

With a free Apple ID you can have 3 sideloaded apps at once (SideStore is one of them) and register 10 App IDs a week. The full app uses 2 App IDs, one for the app and one for its widgets. Apps stop opening after 7 days until SideStore refreshes them.

**LiveContainer**

1. Open the **Sources** tab, add a source and paste the LiveContainer link.
2. Tap **Install** next to ytm-ios.
3. To update, check the version in Sources. If it's newer than the one in your app list, tap **Install** again and choose to **replace** the existing app, not "Install as new". LiveContainer doesn't tell you when there's an update.

LiveContainer can't run app extensions, so there are no widgets and no extra ytm-ios play button. A copy inside LiveContainer is separate from one installed with SideStore, with its own sign-in and downloads.

A version in a source is Aeri's, with the last number multiplied by 100 and the iPhone build number added: 0.5.110 is build 10 of the port of Aeri 0.5.1. Settings in the app shows the Aeri version, 0.5.1.

## Aeri Link

Aeri Link connects ytm-ios with [Aeri](https://github.com/grapedjuice/ytm-rs) 0.5.1 or newer on your computer, over your home network. Both must be on the same network.

To pair them:

1. On the computer, open Aeri > **Settings** > **Connections**, turn on **Aeri Link** and choose **Show code**.
2. On the iPhone, open **Settings** > **Connections** > **Aeri on your computer** > **Connect**.
3. Pick your computer or type its address, then enter the 6-digit code. Allow **Local Network** if iOS asks.

Once paired, **Play on** in Now playing moves the music between them. Sound settings and hidden songs and artists are shared. Sharing your sources is optional and off by default.

Aeri Link is new, so expect some rough edges. For 4 seconds after music moves to an iPhone that is using Bluetooth, a pause from the computer is ignored.

## Status and limits

The app has only been tested on an iPhone 14 Pro Max.

Siri and Shortcuts list your playlists only after the app has been opened once following an install or update.

Aeri's desktop-only features, such as the mini player, the tray, Discord status and Stream Deck, are not in ytm-ios.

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

This version was modified from Aeri 0.5.0 in December 2026, and includes Aeri 0.5.1: an iOS port with a phone interface and the features above. The history of this repository shows each change. The other documents here, such as `PRIVACY.md` and `CONTRIBUTING.md`, come from Aeri and describe the desktop app.

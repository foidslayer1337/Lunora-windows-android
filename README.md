# Lunora

A lightweight music player for iOS, Android, Windows and Linux. Play local files and stream available tracks from SoundCloud. Each device stores its own playlists, settings and listening history. You don't need a Lunora account.

## Downloads

| Platform | Version | Download | Installation |
| --- | --- | --- | --- |
| **Windows** x64 | 3.0.1 | [**Lunora-Windows-3.0.1-x64.zip**](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/windows-v3.0.1/Lunora-Windows-3.0.1-x64.zip) | [Extract and run](#windows) |
| **Linux** x86_64 | 3.0.1 | [**Lunora-Linux-3.0.1-x86_64.flatpak**](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/linux-v3.0.1/Lunora-Linux-3.0.1-x86_64.flatpak) | [Open it or use the terminal](#linux) |
| **Android** | 2.4.0 | [**Lunora.apk**](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/android-v2.4.0/Lunora.apk) | [Install over your existing version](#android) |
| **iOS / iPadOS** 15+ | 2.2.1 | [**Lunora-iOS-2.2.1-unsigned.ipa**](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/ios-v2.2.1/Lunora-iOS-2.2.1-unsigned.ipa) | [Sign it with your Apple account](#ios) |

Updating keeps your playlists. See [where they are stored](#your-playlists-after-an-update).

[All releases](https://github.com/foidslayer1337/Lunora-windows-android/releases) · The interface is in English and Polish on Windows, Linux and Android, and in Polish on iOS.

## Lunora 3 for Windows and Linux

Version 3 is one program written in Rust. It replaces the C# and VLC version for Windows and the Python, GTK and GStreamer version for Linux.

| Windows 11, same computer and playlist | 2.4.2 | 3.0.0 |
| --- | --- | --- |
| Memory after start | 156 MB | 73 MB |
| Memory while streaming | 217 MB | 81 MB |
| Program | a folder with .NET, VLC and yt-dlp | one 11 MB file |

The window repaints only when something on it changes. While it is minimized or covered, it lets go of pictures and draws nothing.

## Language

Windows and Linux from version 3.1.0 and Android from version 2.5.0 show the interface in Polish when the system is in Polish, and in English otherwise. To choose it yourself, open **Settings → Język · Language** (**Ustawienia** in Polish). The change works at once, without a restart, and the app remembers it. Your playlists and presets keep their names. This page uses the English names.

## Features

- **Search** by title or artist, or paste a public Spotify track link.
- **Playlists** support reordering, shuffle and public Spotify links. Windows and Linux also accept Apple Music, YouTube Music and SoundCloud playlists.
- **For You** recommends tracks based on your playlists, related recordings, genre, tags, tempo and dynamics when available.
- **Equalizer** offers six bands from 60 Hz to 15 kHz and custom presets. Windows and Linux also have a ten-band Studio C mode. On Windows and Linux, drag a point or focus the graph and use Left/Right to select a band and Up/Down to adjust it by 1 dB. The first four classic presets match Android. Switch the EQ off to compare without losing your settings.
- **Liquid Glass** design on Windows, Linux and Android. The current cover lights the backdrop. The floating player bends and blurs what scrolls below it. On a computer the edges of the glass follow the light of your pointer.
- **Black and white mode** turns the whole app, covers included, to shades of gray on a deeper black.
- **Appearance sliders** in **Settings** set the accent, backdrop hue, saturation, brightness and how clear or frosted the glass is.
- **Full screen player** shows a large cover with the controls. See [shortcuts](#appearance-and-full-screen).
- **Listening stats** show your total listening time and your top track by time played on each device.

Track availability depends on the provider and your region. Changes to the public catalog or preview pages may affect search and imports.

## Appearance and full screen

Open **Settings → Appearance**. **Black and white mode** switches colors off. **Backdrop color from the cover** takes the backdrop from the current cover. Moving **Backdrop hue** switches it off and uses your own hue. **Reset appearance** resets all sliders.

| | Windows and Linux | Android |
| --- | --- | --- |
| Full screen player | **F** or the button in the player | The button by the title in **Player** |
| Whole app in full screen | **F11** | – |
| Leave | **Esc** | Back, or the same button |

On a computer the controls hide after three seconds of playback and return when you move the pointer. On Android the system bars hide.

## Your playlists after an update

Installing a new version keeps your playlists, equalizer presets and settings. They are stored outside the program files.

| Platform | Library | Daily copies |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%\Lunora\library.json` | `backups` folder next to it |
| Linux | `~/.var/app/io.github.foidslayer1337.Lunora/data/lunora/playlists.json` | `backups` folder next to it |
| Android | App data, with a second copy in the app folder | Inside the app folder |

On Linux, version 3 reads the `library.json` of version 2 once and leaves that file in place.

Lunora keeps the five newest daily copies. If the library is missing or damaged, it restores the newest readable copy. On Windows and Linux it also keeps the damaged file for you.

On Android, install the new APK over the old one. Android accepts it only if both have the same signature. Uninstalling removes the library unless you choose to keep the app data when Android asks.

## Import a playlist on Windows or Linux

Open **Library**, choose **Import playlist**, paste a public link and check the detected service. You can also paste a playlist URL in search and press Enter.

| Source | Link | How Lunora finds the music |
| --- | --- | --- |
| SoundCloud | Public set, `soundcloud.com/artist/sets/name` | Keeps the original recording IDs in playlist order. |
| Apple Music | `music.apple.com/…/playlist/…` | Reads song titles and artists from the public page. |
| YouTube Music | `music.youtube.com/playlist?list=…` | Uses public playlist metadata and cleans up video titles. |
| Spotify | `open.spotify.com/playlist/…` | Uses the public preview, which may contain fewer tracks. |

Apple Music, YouTube Music and Spotify supply names for matching against SoundCloud. The recording can differ from the original. Public views can omit private, deleted, local or region-restricted tracks. Private account libraries require a public playlist link. Lunora never asks for a password or downloads a second copy of the audio for import.

Stop a long import with **Stop import**. Paste the same link again to resume, or use **Retry missing**. Matching 100 tracks takes about 15 seconds on a fast connection. The saved playlist is a local copy. Edits at the source do not automatically sync.

## Desktop audio

Open **Settings → Playback** to see the current source, codec and bitrate when reported by SoundCloud.

Lunora prefers the highest available stream by default. **Save data** targets 96 kb/s. The selection takes effect when the next track loads, including when you restart a track. The available formats depend on the recording. Local files play from disk in either mode.

Try **Full** for a little more bass and a gentle treble lift. Use **Flat** to compare at the same listening volume. Your existing EQ settings stay in place until you change them.

### Volume leveling

**Even out volume** is on by default for Windows and Linux. It measures the music as it plays, after the equalizer, and adjusts gain independently for each track. It works for streams and local files without downloading a second copy. The first seconds and very quiet intros can still differ in level.

The player ignores silence, limits increases to 6 dB and applies the same gain to both stereo channels. A fast guard responds to sudden changes such as a loud chorus after a quiet intro. The slower measurement uses up to 16 seconds of recent active audio so a single loud hit has less influence on the rest of the track. To hear the original levels, turn off **Even out volume** in **Settings**. This option is saved separately from the volume slider and EQ presets.

### Studio C on Windows and Linux

Open **Player → Studio C**. The first time you select it, **Reference C** loads a calibrated curve with softer highs and more upper bass relative to a strongly boosted bass and treble setting. Adjust any of the ten bands independently, then choose **Save preset** to save your own version.

- **Reference C** restores the reference curve. **Reset** or **Flat** sets all ten bands to zero.
- **Classic** restores your six-band controls. Each mode remembers its last curve and its own custom presets. Switching modes enables the EQ. The EQ switch bypasses the selected curve without erasing it.
- Studio C accounts for overlapping filters when setting headroom. The volume slider stays where you left it. Match listening levels when comparing profiles.

The curve sounds the same as in version 2. Tests compare it with measurements of that version at 136 frequencies each at 44.1 and 48 kHz.

## Discord Rich Presence

Open **Settings → Discord** and switch on **Show what I'm listening to**. Discord has to run on the same computer. There is no ID to paste and no account to connect.

Your profile then shows the title, artist, cover and time of the current track. This includes the titles of local files. Pausing clears the activity. Sharing is off until you switch it on. If your activity is hidden, check activity sharing in Discord's privacy settings.

## Windows

1. Close Lunora if an older version is running.
2. Download the ZIP, right-click it and choose **Extract All**.
3. Run `Lunora.exe`. There is nothing to install, and you can keep the file in any folder.

The program has no paid code signing certificate, so Windows may show **Windows protected your PC** on the first start. If you downloaded the ZIP from this page, choose **More info → Run anyway**.

Your playlists from version 2 load automatically. You can then delete the old program folder. The library is kept elsewhere.

## iOS

The GitHub release contains an unsigned ARM64 app for iPhone and iPad. It needs a signature before iOS can run it.

1. Download the IPA above and [Sideloadly](https://sideloadly.io/) for Windows or macOS.
2. Connect your device over USB, trust the computer and select the device in Sideloadly.
3. Drop the IPA into Sideloadly and use your own Apple account to sign and install it. Keep the same account and bundle identifier for updates.
4. If prompted, trust your developer profile in Settings. Free accounts generally require signing again every seven days. See the [Sideloadly FAQ](https://sideloadly.io/faq).

To build from source on a Mac with Xcode 26 and XcodeGen, run these commands from the repository root.

```sh
cd ios
swift Icon.swift
xcodegen generate
open Lunora.xcodeproj
```

Choose your team under **Signing & Capabilities** and select your iPhone as the run destination.

Swipe the mini player left or right to change tracks. Tap the title to open the full player. The app supports background audio and lock screen controls. Imported audio files are copied into the app library. Deleting the app also deletes its local data.

## Android

Download `Lunora.apk` on your phone and open it. Android asks once for permission to install apps from your browser. Install it over your existing version. If Android reports a different signature, keep the old app, because removing it deletes its playlists, and use the migration below.

For a one-time migration from an older GitHub build, keep the old app installed. Extract the [USB migration package](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/android-v2.4.0/Lunora-Android-USB.zip) on Windows and follow the [migration instructions](tools/android-update/Instrukcja.txt). Check your playlists in Lunora Mobile before removing the old app. Future updates only need the APK.

## Linux

Run these commands in any directory. They download the bundle and install it. Flatpak and an internet connection are required. The first installation may download the shared freedesktop 25.08 runtime.

```sh
curl -LO https://github.com/foidslayer1337/Lunora-windows-android/releases/download/linux-v3.0.1/Lunora-Linux-3.0.1-x86_64.flatpak
flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
flatpak install --user flathub org.freedesktop.Platform//25.08
flatpak install --user --bundle ./Lunora-Linux-3.0.1-x86_64.flatpak
flatpak run io.github.foidslayer1337.Lunora
```

Lunora appears in the application menu. It supports Wayland, X11, PulseAudio, PipeWire with PulseAudio compatibility and MPRIS desktop controls. Open files from the file picker or context menu. The app has read-only access to the Music directory.

See [where the library is stored](#your-playlists-after-an-update). Close the player before moving library data. Audio files stay in their original locations.

## Source and tests

| Platform | Source | GitHub Actions |
| --- | --- | --- |
| iOS | [SwiftUI and AVFoundation](ios/) | [ARM64 build and iPhone simulator tests](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/ios.yml) |
| Android | [Gradle project](app/) | [APK build and emulator tests](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/android.yml) |
| Windows and Linux | [Rust, egui, Direct3D 11 and OpenGL](player/) | [Windows](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/windows.yml) and [Linux](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/linux.yml) build and playback tests |

To build the desktop player, install [Rust](https://rustup.rs) 1.92 or newer and run this in the `player` folder. Windows also needs the Visual Studio C++ build tools.

```sh
cargo test
cargo build --release
```

`bash linux/package.sh` packs the Linux build as a Flatpak bundle. Set `LUNORA_DATA` to another folder to try a build without touching your library.

One desktop test presses every control in random order. Others operate the packaged app from outside: through the accessibility tree on Windows, and through MPRIS on Linux with a virtual display and recorded sound output. iOS tests run a simulator build alongside a separate unsigned device build. The Android workflow runs on an Android 15 emulator. These checks cover playback, playlist storage and recovery, the equalizer, listening statistics and live catalog access.

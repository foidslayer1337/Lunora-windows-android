# Lunora

A lightweight music player for iOS, Android, Windows and Linux. Play local files and stream available tracks from SoundCloud. Each device stores its own playlists, settings and listening history. You don't need a Lunora account.

## Downloads

| Platform | Download | Installation |
| --- | --- | --- |
| iOS / iPadOS 15+ | [Unsigned IPA](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/ios-v2.2.1/Lunora-iOS-2.2.1-unsigned.ipa) | [Sign and install the app](#ios) using your Apple account. |
| Android | [APK](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/android-v2.2.1/Lunora.apk) | Install over your existing version. If the signatures differ, keep the old app and follow the [migration guide](#android). |
| Windows x64 | [ZIP](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/windows-v2.5.0/Lunora-Windows-2.5.0-x64.zip) | Extract the entire folder and run `Lunora.exe`. |
| Linux x86_64 | [Flatpak](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/linux-v2.5.0/Lunora-Linux-2.5.0-x86_64.flatpak) | Open in your software manager or [install from the terminal](#linux). |

[All current releases](https://github.com/foidslayer1337/Lunora-windows-android/releases) · The app interface is in Polish.

## Features

- **Search** by title or artist, or paste a public Spotify track link.
- **Playlists** support reordering, shuffle and public Spotify links. Windows and Linux also accept Apple Music, YouTube Music and SoundCloud playlists.
- **For You** recommends tracks based on your playlists, related recordings, genre, tags, tempo and dynamics when available.
- **Equalizer** offers six bands from 60 Hz to 15 kHz and custom presets. Windows and Linux also have a ten-band Studio C mode. On Windows and Linux, drag a point or focus the graph and use Left/Right to select a band and Up/Down to adjust it by 1 dB. The first four classic presets match Android. Switch the EQ off to compare without losing your settings.
- **Liquid Glass** design on Windows, Linux and Android. The current cover lights the backdrop, and the floating player blurs what scrolls below it.
- **Appearance sliders** in **Ustawienia** set the accent, backdrop hue, saturation, brightness and how clear or frosted the glass is.
- **Full screen player** shows a large cover with the controls. See [shortcuts](#appearance-and-full-screen).
- **Listening stats** show your total listening time and your top track by time played on each device.

Track availability depends on the provider and your region. Changes to the public catalog or preview pages may affect search and imports.

## Appearance and full screen

Open **Ustawienia → Wygląd**. **Kolor tła z okładki** takes the backdrop from the current cover. Moving **Odcień tła** switches it off and uses your own hue. **Przywróć domyślny wygląd** resets all sliders.

| | Windows and Linux | Android 2.3 |
| --- | --- | --- |
| Full screen player | **F** or the button in the player | The button by the title in **Odtwarzacz** |
| Whole app in full screen | **F11** | – |
| Leave | **Esc** | Back, or the same button |

On a computer the controls hide after three seconds of playback and return when you move the pointer. On Android the system bars hide.

## Your playlists after an update

Installing a new version keeps your playlists, equalizer presets and settings. They are stored outside the program files.

| Platform | Library | Daily copies |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%\Lunora\library.json` | `backups` folder next to it |
| Linux | `~/.var/app/io.github.foidslayer1337.Lunora/data/lunora/library.json` | `backups` folder next to it |
| Android 2.3 | App data, with a second copy in the app folder | Inside the app folder |

Lunora keeps the five newest daily copies. If the library is missing or damaged, it restores the newest readable copy. On Windows and Linux it also keeps the damaged file for you.

On Android, install the new APK over the old one. Android accepts it only if both have the same signature. Uninstalling removes the library unless you choose to keep the app data when Android asks.

## Import a playlist on Windows or Linux

Open **Biblioteka** (Windows) or **Playlisty** (Linux), choose **Importuj playlistę**, paste a public link and check the detected service. You can also paste a playlist URL in search and press Enter.

| Source | Link | How Lunora finds the music |
| --- | --- | --- |
| SoundCloud | Public set, `soundcloud.com/artist/sets/name` | Keeps the original recording IDs in playlist order. |
| Apple Music | `music.apple.com/…/playlist/…` | Reads song titles and artists from the public page. |
| YouTube Music | `music.youtube.com/playlist?list=…` | Uses public playlist metadata and cleans up video titles. |
| Spotify | `open.spotify.com/playlist/…` | Uses the public preview, which may contain fewer tracks. |

Apple Music, YouTube Music and Spotify supply names for matching against SoundCloud. The recording can differ from the original. Public views can omit private, deleted, local or region-restricted tracks. Private account libraries require a public playlist link. Lunora never asks for a password or downloads a second copy of the audio for import.

Stop a long import with **Zatrzymaj import**. Paste the same link again to resume, or use **Ponów brakujące** on Windows and **Ponów dopasowanie** on Linux. Matching can take several minutes for long lists. The saved playlist is a local copy. Edits at the source do not automatically sync.

## Desktop audio

Open **Ustawienia → Odtwarzanie** to see the current source, codec and bitrate when reported by SoundCloud.

Lunora prefers the highest available stream by default. **Oszczędzaj dane** targets 96 kb/s. The selection takes effect when the next track loads, including when you restart a track. The available formats depend on the recording. Local files play from disk in either mode.

Try **Pełnia** for a little more bass and a gentle treble lift. Use **Płasko** to compare at the same listening volume. Your existing EQ settings stay in place until you change them.

### Volume leveling

**Wyrównuj głośność** is on by default for Windows and Linux. It measures the music as it plays, after the equalizer, and adjusts gain independently for each track. It works for streams and local files without downloading a second copy. The first seconds and very quiet intros can still differ in level.

The player ignores silence, limits increases to 6 dB and applies the same gain to both stereo channels. A fast guard responds to sudden changes such as a loud chorus after a quiet intro. The slower measurement uses up to 16 seconds of recent active audio so a single loud hit has less influence on the rest of the track. To hear the original levels, turn off **Wyrównuj głośność** in **Ustawienia**. This option is saved separately from the volume slider and EQ presets.

### Studio C on Windows and Linux

On Windows open **Odtwarzacz → Studio C**. On Linux open **Korektor → Studio C**. The first time you select it, **Wzorzec C** loads a calibrated curve with softer highs and more upper bass relative to a strongly boosted bass and treble setting. Adjust any of the ten bands independently, then choose **Zapisz preset** to save your own version.

- **Wzorzec C** restores the reference curve. **Wyzeruj** or **Płasko** sets all ten bands to zero.
- **Klasyczny** restores your six-band controls. Each mode remembers its last curve and its own custom presets. Switching modes enables the EQ. The EQ switch bypasses the selected curve without erasing it.
- Studio C accounts for overlapping filters when setting headroom. The volume slider stays where you left it. Match listening levels when comparing profiles.

The Windows audio tests measure the change in frequency response with generated tones. The Linux tests check the installed Flatpak against those measurements at 136 frequencies each at 44.1 and 48 kHz. They also check stereo channel isolation, EQ bypass, live switching and saved presets.

## Discord Rich Presence

Sharing is off by default. When enabled, Lunora sends the track title, artist and playback timing to the local Discord desktop client. This includes music from local files. Pausing playback clears the activity.

1. Open the [Discord Developer Portal](https://discord.com/developers/applications), select **New Application** and name it **Lunora**.
2. Copy the **Application ID** from **General Information**. Keep your tokens and client secret private.
3. Start Discord on your computer. On Linux, launch Discord before the Lunora Flatpak so the socket is available.
4. Open [desktop audio settings](#desktop-audio) and paste the ID under **Discord Rich Presence**. Select **Zapisz ID**, then enable **Udostępniaj**.
5. Play a track and look for **Połączono**. If your activity is hidden, check activity sharing in Discord's privacy settings.

The ID stays in your local settings. Turn off **Udostępniaj** to stop sharing. Clear the field and select **Zapisz ID** to forget the ID.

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

For a one-time migration from an older GitHub build, keep the old app installed. Extract the [USB migration package](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/android-v2.2.1/Lunora-Android-USB.zip) on Windows and follow the [migration instructions](tools/android-update/Instrukcja.txt). Check your playlists in Lunora Mobile before removing the old app. Future updates only need the APK.

## Linux

Run these commands in the directory containing the downloaded bundle. Flatpak and an internet connection are required. The first installation may download the shared GNOME 50 runtime.

```sh
flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
flatpak install --user flathub org.gnome.Platform//50
flatpak install --user --bundle ./Lunora-Linux-2.5.0-x86_64.flatpak
flatpak run io.github.foidslayer1337.Lunora
```

Lunora appears in the application menu. It supports Wayland, X11, PulseAudio, PipeWire with PulseAudio compatibility and MPRIS desktop controls. Open files from the file picker or context menu. The app has read-only access to the Music directory.

See [where the library is stored](#your-playlists-after-an-update). Close the player before moving library data. Audio files stay in their original locations.

## Source and tests

| Platform | Source | GitHub Actions |
| --- | --- | --- |
| iOS | [SwiftUI and AVFoundation](ios/) | [ARM64 build and iPhone simulator tests](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/ios.yml) |
| Android | [Gradle project](app/) | [APK build and emulator tests](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/android.yml) |
| Windows | [C# and WPF](desktop/) | [Windows build and playback tests](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/windows.yml) |
| Linux | [Python, C, GTK 4 and GStreamer](linux/) | [Flatpak installation and playback tests](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/linux.yml) |

The Windows workflow builds the leveler with MinGW-w64 and the pinned VLC 3.0.24 headers before running .NET. For local builds, check out the matching [VLC source](https://github.com/videolan/vlc/tree/6de05adcbaf2e8b85fe86aad4169393098628119) at `vlc-sdk` and run the native build command in [windows.yml](.github/workflows/windows.yml) from the project root first.

To build the Linux bundle, run `bash linux/package.sh` from the repository root on x86_64 Linux with Flatpak, curl, SVG support, a C11 compiler, pkg-config and GStreamer audio development headers (gstreamer-audio-1.0). The build bundles the native Studio C filter inside the app. It does not install a system-wide plugin. The script verifies the SHA-256 checksum of [yt-dlp](https://github.com/yt-dlp/yt-dlp), which runs in a separate process during search and stream resolution. Lunora prepares the next stream URL without downloading the entire queue.

Linux tests use a virtual display and PulseAudio output. iOS tests run a simulator build alongside a separate unsigned device build. The Android workflow runs on an Android 15 emulator. These checks cover playback, playlist storage and recovery, the equalizer, listening statistics and live catalog access.

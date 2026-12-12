# Lunora

Lekki odtwarzacz muzyki na iOS, Androida, Windows i Linuksa. Słuchaj plików z urządzenia i nagrań dostępnych na SoundCloud. Każda wersja zapisuje playlisty, ustawienia i statystyki lokalnie, bez konta Lunory.

## Pobierz wersję 2.2.1

| System | Pobierz | Uruchomienie |
| --- | --- | --- |
| iOS / iPadOS 15+ | [IPA bez podpisu](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/ios-v2.2.1/Lunora-iOS-2.2.1-unsigned.ipa) | [Podpisz i zainstaluj na swoim urządzeniu](#ios). |
| Linux x86_64 | [Flatpak](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/linux-v2.2.1/Lunora-Linux-2.2.1-x86_64.flatpak) | Otwórz pakiet w menedżerze oprogramowania lub użyj terminala. |
| Windows x64 | [ZIP](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/windows-v2.2.1/Lunora-Windows-2.2.1-x64.zip) | Rozpakuj cały folder i uruchom `Lunora.exe`. |
| Android | [APK](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/android-v2.2.1/Lunora.apk) | Zainstaluj na obecnej wersji. Jeśli Android zgłosi inny podpis, zachowaj aplikację i użyj [pakietu migracji USB](https://github.com/foidslayer1337/Lunora-windows-android/releases/download/android-v2.2.1/Lunora-Android-USB.zip). |

## iOS

Plik `.ipa` zawiera aplikację na urządzenia ARM64. Wydanie z GitHuba wymaga podpisania przez użytkownika.

1. Na Windowsie lub macOS pobierz [Sideloadly](https://sideloadly.io/) i plik IPA z tabeli.
2. Podłącz iPhone’a lub iPada przez USB, zaakceptuj połączenie z komputerem i wybierz urządzenie w Sideloadly.
3. Przeciągnij IPA do okna programu. Użyj własnego konta Apple do podpisania i instalacji. Przy aktualizacjach zachowaj to samo konto oraz identyfikator aplikacji.
4. Jeśli system tego wymaga, zaufaj własnemu profilowi deweloperskiemu w ustawieniach urządzenia. Przy darmowym koncie podpis zwykle trzeba odnawiać co 7 dni. [FAQ Sideloadly](https://sideloadly.io/faq)

Alternatywnie na Macu z Xcode 26 i XcodeGen uruchom w katalogu `ios` kolejno `swift Icon.swift`, `xcodegen generate` i `open Lunora.xcodeproj`. Wybierz własny zespół w Signing & Capabilities i uruchom projekt na iPhonie.

Lunora obsługuje ekran blokady i odtwarzanie w tle. Przesuń miniodtwarzacz w lewo lub prawo, żeby zmienić utwór. Dotknij tytułu, aby zobaczyć pełny odtwarzacz. Aplikacja kopiuje wybrane pliki audio do własnej biblioteki. Usunięcie aplikacji usuwa także jej lokalne dane.

## Linux

W katalogu z pobranym plikiem uruchom poniższe polecenia. Potrzebujesz Flatpaka i połączenia z internetem. Przy pierwszej instalacji Flatpak może pobrać dodatkowo współdzielone środowisko GNOME 50.

```sh
flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
flatpak install --user flathub org.gnome.Platform//50
flatpak install --user --bundle ./Lunora-Linux-2.2.1-x86_64.flatpak
flatpak run io.github.foidslayer1337.Lunora
```

Lunora pojawi się w menu aplikacji. Obsługuje Wayland i X11, dźwięk przez PulseAudio lub zgodny interfejs PipeWire oraz sterowanie z pulpitu przez MPRIS. Pliki można otwierać przez okno wyboru lub menu kontekstowe. Katalog Muzyka udostępniony jest tylko do odczytu.

Biblioteka Linuksa znajduje się w `~/.var/app/io.github.foidslayer1337.Lunora/data/lunora/library.json`. Przed przeniesieniem danych zamknij odtwarzacz. Pliki muzyczne pozostają w swoim pierwotnym miejscu.

## Funkcje

- **Szukaj** przyjmuje tytuł, wykonawcę i publiczny link do utworu Spotify.
- **Playlisty** umożliwiają zmianę kolejności, odsłuch losowy oraz import z linku Spotify. Lunora odczytuje publiczny podgląd i wyszukuje odpowiedniki na SoundCloud. Podgląd może być krótszy od oryginału. Niedopasowane utwory można ponowić. Spotify służy wyłącznie do pobierania metadanych.
- **Dla Ciebie** wykorzystuje utwory z playlist, podobne nagrania, gatunki, tagi, tempo i dynamikę, jeśli dane są dostępne.
- **Korektor** udostępnia sześć pasm od 60 Hz do 15 kHz i zapis własnych ustawień.
- **Statystyki** pokazują czas słuchania i ulubiony utwór według czasu odtwarzania na danym urządzeniu.

## Kod i testy

| Platforma | Kod | Automatyzacja |
| --- | --- | --- |
| iOS | [SwiftUI i AVFoundation](ios/) | [Kompilacja ARM64 oraz testy w symulatorze](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/ios.yml) |
| Linux | [Python, GTK 4 i GStreamer](linux/) | [Budowa i test zainstalowanego Flatpaka](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/linux.yml) |
| Windows | [C# i WPF](desktop/) | [Budowa i test Windows](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/windows.yml) |
| Android | [Projekt Gradle](app/) | [Budowa APK](https://github.com/foidslayer1337/Lunora-windows-android/actions/workflows/android.yml) |

Pakiet linuksowy buduje się poleceniem `bash linux/package.sh` w katalogu repozytorium na Linuksie x86_64 z Flatpakiem, curl i obsługą ikon SVG. Skrypt sprawdza sumę SHA-256 pobranego [yt-dlp](https://github.com/yt-dlp/yt-dlp), który działa jako osobny proces podczas wyszukiwania i ustalania adresów audio. Aplikacja przygotowuje adres następnego utworu bez pobierania całej kolejki.

Testy w GitHub Actions uruchamiają pakiet w wirtualnej sesji graficznej z wyjściem PulseAudio. Sprawdzają lokalne odtwarzanie, sterowanie, bibliotekę, korektor, statystyki i usługi sieciowe. Dostępność nagrań zależy od regionu oraz dostawcy.

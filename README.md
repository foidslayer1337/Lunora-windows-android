# BigP Player

Androidowy odtwarzacz oparty na Spotify Web Playback SDK. Wyszukuje utwory w katalogu Spotify i streamuje je bezposrednio w lokalnym odtwarzaczu BigP Player. Nie steruje aplikacja Spotify. Pelny streaming wymaga konta Spotify Premium.

## Konfiguracja Spotify

1. W Spotify Developer Dashboard wlacz Web Playback SDK dla aplikacji.
2. Ustaw redirect URI dokladnie na `bigpplayer://callback`.
3. Client ID jest wpisany w `app/src/main/java/pl/bigp/player/MainActivity.java`.
4. Otworz projekt w Android Studio, zsynchronizuj Gradle i uruchom aplikacje.
5. Nacisnij **Polacz ze Spotify** i zaakceptuj wymagane zgody.

## Odtwarzanie

Wpisz tytul lub wykonawce i wybierz wynik. Aplikacja obsluguje odtwarzanie, pauze, poprzedni i nastepny utwor oraz przewijanie.

Player streamuje dzwiek przez Spotify i nie zapisuje plikow audio ani nie pobiera utworow offline. Spotify udostepnia metadane oraz okladki przez swoje API.

Spotify wspiera Web Playback SDK w mobilnych przegladarkach. Wersja Android osadza SDK w WebView; kompatybilnosc EME/DRM zalezy od wersji Android System WebView. Jesli WebView nie odtworzy audio, player bedzie trzeba przeniesc do instalowalnej aplikacji webowej uruchamianej w Chrome.

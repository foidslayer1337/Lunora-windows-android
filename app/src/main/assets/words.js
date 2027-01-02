// English texts of the interface. The page and the scripts are written in Polish, which is also the key here.
const english = {
  // Page
  'Szukaj':'Search', 'Szukaj muzyki':'Search for music', 'Utwór, artysta lub link':'Song, artist or link', 'Dla Ciebie':'For You', 'Odśwież':'Refresh',
  'Otwórz odtwarzacz':'Open player', 'Pozycja utworu':'Song position', 'Biblioteka':'Library', 'Odtwarzacz':'Player', 'Statystyki':'Stats', 'Ustawienia':'Settings',
  'Nowa playlista':'New playlist', 'Plik z telefonu':'File from phone', 'Import ze Spotify':'Import from Spotify', 'Link do publicznej playlisty':'Link to a public playlist',
  'Link do playlisty Spotify':'Spotify playlist link', 'Importuj':'Import', '‹ Playlisty':'‹ Playlists', 'Odtwórz':'Play', 'Losowo':'Shuffle', 'Dodaj grany utwór':'Add current song',
  'Zmień nazwę':'Rename', 'Usuń playlistę':'Delete playlist', 'Wybierz utwór':'Choose a song', 'Pełny ekran':'Full screen', 'Zamknij pełny ekran':'Close full screen',
  'Sterowanie muzyką':'Playback controls', 'Poprzedni utwór':'Previous song', 'Następny utwór':'Next song', 'Odtwarzaj':'Play', 'Pauza':'Pause', 'Teraz gra':'Now playing',
  'Korektor dźwięku':'Equalizer', 'Zapisz preset':'Save preset', 'Wyzeruj':'Reset', 'Czas słuchania':'Listening time', 'Łącznie na tym telefonie':'In total on this phone',
  'Najdłużej słuchany utwór':'Your top song', 'Jeszcze tu cicho':'Quiet so far', 'Włącz muzykę, a pojawi się tu Twój faworyt.':'Play some music and your favorite will show up here.',
  'Wygląd':'Appearance', 'Jak w systemie':'Same as system', 'Tryb czarno-biały':'Black and white mode', 'Kolor tła z okładki':'Backdrop color from the cover', 'Akcent':'Accent',
  'Odcień tła':'Backdrop hue', 'Nasycenie':'Saturation', 'Jasność':'Brightness', 'Szkło: przejrzyste – matowe':'Glass: clear – frosted', 'Przywróć domyślny wygląd':'Reset appearance',
  'Zatrzymaj':'Stop', 'Zamknij':'Close', 'Zakładki':'Tabs', 'Zapisz':'Save',
  // Equalizer
  'Płasko':'Flat', 'Bas':'Bass', 'Wokal':'Vocal', ' (własny)':' (my own)', '2,4 kHz':'2.4 kHz',
  // Search and suggestions
  'Wyniki · SoundCloud':'Results · SoundCloud', 'Szukam…':'Searching…', 'Wersje na SoundCloud · ':'Versions on SoundCloud · ', 'Brak wyników. Spróbuj podać sam tytuł.':'No results. Try just the title.',
  'Źródło nie odpowiedziało. Spróbuj ponownie za chwilę.':'The source did not answer. Try again in a moment.',
  'Dodaj utwór do playlisty, a znajdziesz tu podobne nagrania.':'Add a song to a playlist to find similar music here.',
  'Dobieram utwory z Twoich playlist…':'Choosing songs based on your playlists…', 'W klimacie: ':'In the mood of: ', 'Podobne do ':'Similar to ',
  'Ostatnie polecenia. Odśwież, aby spróbować ponownie.':'Your last suggestions. Refresh to try again.', 'Brak nowych propozycji. Spróbuj odświeżyć później.':'No new suggestions. Try refreshing later.',
  // Playback
  'Łączenie ze źródłem audio…':'Connecting to the audio source…', 'Źródło nie udostępniło audio. Spróbuj innego wyniku.':'The source has no audio. Try another result.', 'Plik jest niedostępny.':'The file is not available.',
  'Nie udało się odtworzyć nagrania. Spróbuj ponownie lub wybierz inny utwór.':'Could not play the recording. Try again or choose another song.', 'Nie udało się wznowić.':'Could not resume.',
  // Playlists
  'Utwórz pierwszą playlistę.':'Create your first playlist.', 'Playlista jest pusta.':'This playlist is empty.', 'Bez dopasowania · ':'Not matched · ', 'Usunąć „':'Delete “',
  'Wybierz playlistę i uruchom utwór.':'Choose a playlist and play a song.', 'Ten utwór jest już na playliście.':'This song is already in the playlist.', 'Dodano do ':'Added to ',
  'Nie udało się zapisać utworu. Sprawdź wolne miejsce.':'Could not save the song. Check your free space.', 'Opcje: ':'Options: ', 'Utwórz playlistę z tym utworem':'Create a playlist with this song',
  'Czas trwania ':'Length ',   'Czas trwania niedostępny':'Length not available',   'Przesuń wyżej':'Move up', 'Przesuń niżej':'Move down', 'Usuń z tej playlisty':'Remove from this playlist',
  'Pamięć przeglądarki jest pełna. Zmiany trafiają do kopii w aplikacji.':'Web storage is full. Changes go to the copy in the app.', 'Przywrócono playlisty z kopii w aplikacji.':'Your playlists were restored from the copy in the app.',
  // Import
  'Wklej link open.spotify.com/playlist/…':'Paste a link like open.spotify.com/playlist/…', 'Odczytuję publiczny podgląd Spotify…':'Reading the public Spotify preview…',
  'Podgląd Spotify nie zwrócił utworów. Sprawdź, czy playlista jest publiczna.':'The Spotify preview has no songs. Check that the playlist is public.',
  'SoundCloud nie odpowiada. Wklej link ponownie, żeby wznowić.':'SoundCloud is not answering. Paste the link again to resume.', 'Zatrzymano. ':'Stopped. ', 'Import zakończony. ':'Import finished. ',
  'Odczytano z podglądu: ':'Read from the preview: ', '. Dopasowane: ':'. Matched: ', '. Bez dopasowania: ':'. Not matched: ', 'Nie udało się zaimportować playlisty.':'Could not import the playlist.',
  'Najpierw zakończ albo zatrzymaj import.':'Finish or stop the import first.',
  // Stats
  'Czas słuchania · ':'Listening time · ', 'Nie udało się odczytać statystyk.':'Could not read your stats.'
};
// 'pl', 'en' or empty for the language of the phone.
function checkedLanguage(value) { return value === 'pl' || value === 'en' ? value : ''; }
let language = '';
try { language = checkedLanguage(JSON.parse(localStorage.getItem('language'))); } catch {}
const inEnglish = (language || (/^pl\b/i.test(navigator.language || '') ? 'pl' : 'en')) === 'en';
function tr(polish) { return inEnglish && english[polish] || polish; }
// Files without an artist keep the Polish name in the library.
function artistName(song) { return song?.artist === 'Z telefonu' ? (inEnglish ? 'From phone' : song.artist) : song?.artist || ''; }
function songCount(n) { return inEnglish ? n + (n === 1 ? ' song' : ' songs') : n + ' utw.'; }
// The note about suggestions is saved in Polish.
function feedNoteText(note) {
  if (!inEnglish) return note;
  return String(note || '').replace(/^(W klimacie: |Podobne do )/, tr).replace(/„/g, '“');
}
function translatePage() {
  document.documentElement.lang = inEnglish ? 'en' : 'pl';
  if (!inEnglish) return;
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode, text = node.data.trim();
    if (text && !node.parentElement.closest('script,[lang]:not(html)')) node.data = node.data.replace(text, () => tr(text));
  }
  for (const name of ['aria-label', 'placeholder'])
    for (const node of document.querySelectorAll('[' + name + ']')) node.setAttribute(name, tr(node.getAttribute(name)));
}
translatePage();

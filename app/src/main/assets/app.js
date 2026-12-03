const byId = id => document.getElementById(id);
const audio = byId('audio');
const api = 'https://discoveryprovider.audius.co/v1';
let queue = [], index = -1, localUrl, searchVersion = 0, playVersion = 0;
function play(list, position) {
  const song = list[position];
  if (!song) return;
  const version = ++playVersion;
  queue = list; index = position;
  byId('prev').disabled = index === 0;
  byId('next').disabled = index + 1 >= queue.length;
  byId('title').textContent = song.name;
  byId('artist').textContent = song.artist;
  audio.src = song.src;
  if (localUrl && localUrl !== song.src) { URL.revokeObjectURL(localUrl); localUrl = null; }
  byId('status').textContent = '';
  audio.play().catch(() => { if (version === playVersion) byId('status').textContent = 'Nie udało się odtworzyć nagrania. Spróbuj ponownie lub wybierz inny utwór.'; });
}
audio.onended = () => play(queue, index + 1);
byId('next').onclick = () => play(queue, index + 1);
byId('prev').onclick = () => play(queue, index - 1);
byId('file').onchange = e => {
  const file = e.target.files[0];
  if (!file) return;
  const src = URL.createObjectURL(file);
  play([{name:file.name, artist:'Z telefonu', src}], 0);
  localUrl = src;
  e.target.value = '';
};
async function load(query) {
  const version = ++searchVersion;
  byId('results').replaceChildren();
  byId('heading').textContent = query ? 'Wyniki · Audius' : 'Popularne na Audius';
  byId('status').textContent = 'Ładowanie…';
  try {
    const path = query ? '/tracks/search?query=' + encodeURIComponent(query) : '/tracks/trending?time=week';
    const response = await fetch(api + path + '&limit=30&app_name=Lunora');
    if (!response.ok) throw Error();
    const {data} = await response.json();
    if (version !== searchVersion) return;
    const songs = data.filter(t => t.id && t.is_streamable !== false && !t.is_stream_gated && t.access?.stream !== false)
      .map(t => ({name:t.title, artist:t.user?.name || 'Audius', image:t.artwork?.['150x150'], src:api+'/tracks/'+encodeURIComponent(t.id)+'/stream?app_name=Lunora'}));
    byId('status').textContent = songs.length ? '' : 'Brak dostępnych nagrań.';
    songs.forEach((song, i) => {
      const row = document.createElement('button');
      const art = document.createElement(song.image ? 'img' : 'span');
      if (song.image) { art.src = song.image; art.alt = ''; art.loading = 'lazy'; }
      else { art.className = 'note'; art.textContent = '♫'; }
      const label = document.createElement('span'), name = document.createElement('strong'), artist = document.createElement('small');
      name.textContent = song.name; artist.textContent = song.artist;
      label.append(name, artist); row.append(art, label);
      row.onclick = () => play(songs, i);
      byId('results').append(row);
    });
  } catch { if (version === searchVersion) byId('status').textContent = 'Katalog jest niedostępny. Ponów wyszukiwanie lub otwórz plik z telefonu.'; }
}
document.querySelector('form').onsubmit = e => { e.preventDefault(); load(byId('query').value.trim()); };
load('');
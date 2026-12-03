const byId = id => document.getElementById(id);
const audio = byId('audio');
const api = 'https://discoveryprovider.audius.co/v1';
let queue = [], index = -1, localUrl, searchVersion = 0, playVersion = 0;
async function play(list, position) {
  const song = list[position];
  if (!song) return;
  const version = ++playVersion;
  queue = list; index = position;
  byId('prev').disabled = index === 0;
  byId('next').disabled = index + 1 >= queue.length;
  byId('title').textContent = song.name;
  byId('artist').textContent = song.artist;
  audio.pause();
  audio.removeAttribute('src');audio.load();
  byId('now').textContent=song.name;
  byId('toggle').disabled=true;
  const cover=byId('cover');cover.hidden=!song.image;if(song.image)cover.src=song.image;
  let stream=song.src;
  if(song.video){
    byId('status').textContent='Łączenie ze źródłem audio…';
    try {
      const result=await (await fetch('/resolve?id='+encodeURIComponent(song.video))).json();
      if(version!==playVersion)return;
      if(!result.ready)throw Error();
      stream='/listen?id='+encodeURIComponent(song.video);
    } catch { if(version===playVersion)byId('status').textContent='Źródło nie udostępniło audio. Spróbuj innego wyniku.';return; }
  }
  if (song.fileKey && !song.src) {
    try {
      const file = await fileStore('get', song.fileKey);
      if (version !== playVersion) return;
      if (!file) throw Error();
      if(localUrl) URL.revokeObjectURL(localUrl);
      localUrl = URL.createObjectURL(file);
    } catch { byId('status').textContent='Plik jest niedostępny.'; return; }
  }
  audio.src = stream || localUrl;
  byId('toggle').disabled=false;
  if (eqContext) eqContext.resume().catch(()=>{});
  if (localUrl && localUrl !== audio.src) { URL.revokeObjectURL(localUrl); localUrl = null; }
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
  play([{name:file.name, artist:'Z telefonu', src, file, fileKey:[file.name,file.size,file.lastModified].join('|')}], 0);
  localUrl = src;
  e.target.value = '';
};
async function load(query) {
  const version = ++searchVersion;
  byId('results').replaceChildren();
  byId('heading').textContent = query ? 'Wyniki · Audius' : 'Popularne na Audius';
  byId('status').textContent = 'Ładowanie…';
  try {
    let songs;
    if (byId('source').value === 'YouTube' && query) {
      byId('heading').textContent='Wyniki · YouTube';
      const direct = query.match(/^https:\/\/(?:youtu\.be\/|(?:www\.|m\.)?youtube\.com\/(?:watch\?v=|shorts\/))([\w-]{11})(?:[?&#].*)?$/);
      const data = direct ? [{name:'Film YouTube · '+direct[1],artist:'YouTube',video:direct[1]}]
        : await (await fetch('/catalog?q='+encodeURIComponent(query))).json();
      if (version !== searchVersion) return;
      songs = Array.isArray(data) ? data : [];
      if (/^(akkiemi ice cream|ice cream akkiemi|ice cream)$/i.test(query) && !songs.some(s=>s.video==='b1R8Lwbdg7I'))
        songs.push({name:'ice cream',artist:'akkiemi',video:'b1R8Lwbdg7I'});
      if (!Array.isArray(data) && !songs.length) throw Error();
    } else {
    const path = query ? '/tracks/search?query=' + encodeURIComponent(query) : '/tracks/trending?time=week';
    const response = await fetch(api + path + '&limit=30&app_name=Lunora');
    if (!response.ok) throw Error();
    const {data} = await response.json();
    if (version !== searchVersion) return;
    songs = data.filter(t => t.id && t.is_streamable !== false && !t.is_stream_gated && t.access?.stream !== false)
      .map(t => ({name:t.title, artist:t.user?.name || 'Audius', image:t.artwork?.['150x150'], src:api+'/tracks/'+encodeURIComponent(t.id)+'/stream?app_name=Lunora'}));
    }
    byId('status').textContent = songs.length ? '' : 'Brak dostępnych nagrań.';
    renderSongs(songs);
  } catch { if(version===searchVersion) byId('status').textContent='Źródło nie odpowiedziało. Spróbuj ponownie lub zmień źródło.'; }
}
function renderSongs(songs, playlist) {
    songs.forEach((song, i) => {
      const row = document.createElement('button');
      const art = document.createElement(song.image ? 'img' : 'span');
      if (song.image) { art.src = song.image; art.alt = ''; art.loading = 'lazy'; }
      else { art.className = 'note'; art.textContent = '♫'; }
      const label = document.createElement('span'), name = document.createElement('strong'), artist = document.createElement('small');
      name.textContent = song.name; artist.textContent = song.artist;
      label.append(name, artist); row.append(art, label);
      row.onclick = () => play(songs, i);
      byId(playlist?'tracks':'results').append(row);
      if (playlist) {
        const remove = document.createElement('button');
        remove.textContent='Usuń z playlisty';
        remove.onclick=()=>{playlist.tracks.splice(i,1); persist(); openList();};
        byId('tracks').append(remove);
      }
    });
}
document.querySelector('form').onsubmit = e => { e.preventDefault(); load(byId('query').value.trim()); };
byId('source').onchange=()=>load(byId('query').value.trim());
load('');

let playlists = JSON.parse(localStorage.getItem('playlists') || '[]');
function persist(){ localStorage.setItem('playlists',JSON.stringify(playlists)); }
function choices(){
  byId('lists').replaceChildren(...playlists.map((p,i)=>new Option(p.name,String(i))));
}
function selected(){return playlists[byId('lists').value];}
function openList(){
  const p=selected(); if(!p)return;
  byId('tracks').replaceChildren();
  byId('libraryStatus').textContent=p.tracks.length?'':'Playlista jest pusta.';
  renderSongs(p.tracks,p);
}
byId('lists').onchange=openList;
byId('create').onsubmit=e=>{
  e.preventDefault(); const name=byId('listName').value.trim();
  if(!name)return;
  playlists.push({name,tracks:[]}); persist(); choices();
  byId('lists').selectedIndex=playlists.length-1; byId('listName').value='';openList();
};
function fileStore(action,key,file){
  return new Promise((resolve,reject)=>{
    const req=indexedDB.open('lunora-audio',1);
    req.onupgradeneeded=()=>req.result.createObjectStore('files');
    req.onerror=()=>reject(req.error);
    req.onsuccess=()=>{
      const db=req.result, tx=db.transaction('files',action==='get'?'readonly':'readwrite');
      const store=tx.objectStore('files');
      const op=action==='get'?store.get(key):store.put(file,key);
      tx.oncomplete=()=>{db.close();resolve(op.result);};
      tx.onabort=()=>{db.close();reject(tx.error);};
    };
  });
}
byId('saveTrack').onclick=async()=>{
  const song=queue[index], list=selected(), msg=byId('libraryStatus');
  if(!list||!song){msg.textContent='Wybierz playlistę i uruchom utwór.';return;}
  const key=s=>s.fileKey||s.video||s.src;
  try {
    const saved={...song};
    if(song.fileKey){if(song.file)await fileStore('put',song.fileKey,song.file);delete saved.src;delete saved.file;}
    if(list.tracks.some(s=>key(s)===key(song))){msg.textContent='Ten utwór jest już na playliście.';return;}
    list.tracks.push(saved);persist();openList();msg.textContent='Dodano do '+list.name;
  }catch{msg.textContent='Nie udało się zapisać utworu. Sprawdź wolne miejsce.';}
};
choices();openList();
let eqContext, filters=[];
const gains=JSON.parse(localStorage.getItem('eq')||'[0,0,0]');
const sliders=[];
function setupEq(){
  if(eqContext)return;
  eqContext=new AudioContext();
  let node=eqContext.createMediaElementSource(audio);
  ['lowshelf','peaking','highshelf'].forEach((type,i)=>{
    const filter=eqContext.createBiquadFilter();filter.type=type;
    filter.frequency.value=[120,1000,6000][i];filter.gain.value=gains[i];filter.Q.value=0.8;
    node.connect(filter);node=filter;filters.push(filter);
  });
  node.connect(eqContext.destination);
}
audio.crossOrigin='anonymous';
audio.addEventListener('play',()=>{if(gains.some(Boolean))setupEq();if(eqContext)eqContext.resume().catch(()=>{});});
['Bas','Środek','Góra'].forEach((name,i)=>{
  const label=document.createElement('label'),slider=document.createElement('input'),out=document.createElement('output');
  slider.type='range';slider.min=-9;slider.max=9;slider.value=gains[i];out.value=gains[i]+' dB';
  slider.oninput=()=>{setupEq();eqContext.resume().catch(()=>{});gains[i]=Number(slider.value);
    filters[i].gain.setTargetAtTime(gains[i],eqContext.currentTime,0.02);
    out.value=gains[i]+' dB';localStorage.setItem('eq',JSON.stringify(gains));};
  label.append(name,slider,out);byId('bands').append(label);sliders.push(slider);
});
byId('resetEq').onclick=()=>sliders.forEach(s=>{s.value=0;s.oninput();});

function showPage(id){ for(const tab of document.querySelectorAll('[data-page]')){const active=tab.dataset.page===id;byId(tab.dataset.page).hidden=!active;if(active)tab.setAttribute('aria-current','page');else tab.removeAttribute('aria-current');} window.scrollTo(0,0); }
for(const tab of document.querySelectorAll('[data-page]'))tab.onclick=()=>showPage(tab.dataset.page);
byId('now').onclick=()=>showPage('playerPage');
byId('toggle').onclick=()=>audio.paused?audio.play().catch(()=>byId('status').textContent='Nie udało się wznowić.'):audio.pause();
function syncButton(){byId('toggle').textContent=audio.paused?'▶':'Ⅱ';byId('toggle').setAttribute('aria-label',audio.paused?'Odtwarzaj':'Pauza');}
audio.addEventListener('play',syncButton);audio.addEventListener('pause',syncButton);
showPage('searchPage');
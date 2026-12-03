const byId = id => document.getElementById(id);
const audio = byId('audio');

let queue = [], index = -1, localUrl, searchVersion = 0, playVersion = 0;
async function play(list, position) {
  const song = list[position];
  if (!song) return;
  const version = ++playVersion;
  queue = list.slice(); index = position;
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
  const sourceId=song.soundcloud || song.video;
  if(sourceId){
    byId('status').textContent='Łączenie ze źródłem audio…';
    try {
      const result=await (await fetch('/resolve?id='+encodeURIComponent(sourceId))).json();
      if(version!==playVersion)return;
      if(!result.ready)throw Error();
      stream=result.hls || '/listen?id='+encodeURIComponent(sourceId);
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
  byId('heading').textContent=query?'Wyniki · SoundCloud':'';
  byId('status').textContent=query?'Szukam…':'';
  if(!query)return;
  try {
    const spotify=query.match(/^(?:https:\/\/open\.spotify\.com\/(?:intl-[a-z]+\/)?track\/|spotify:track:)([a-zA-Z0-9]{22})(?:[?#].*)?$/);
    if(spotify){
      const meta=await (await fetch('/spotify?id='+spotify[1])).json();
      if(version!==searchVersion)return;
      if(!meta.title)throw Error();
      query=meta.title;
      byId('heading').textContent='Wersje na SoundCloud · '+query;
    }
    const songs=await (await fetch('/catalog?q='+encodeURIComponent(query))).json();
    if(version!==searchVersion)return;
    if(!Array.isArray(songs))throw Error();
    byId('status').textContent=songs.length?'':'Brak wyników. Spróbuj podać sam tytuł.';
    renderSongs(songs);
  } catch { if(version===searchVersion) byId('status').textContent='Źródło nie odpowiedziało. Spróbuj ponownie za chwilę.'; }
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
      const line=document.createElement('div');line.className='songline';line.append(row);
      const more=document.createElement('button');more.className='more';more.textContent='•••';
      more.setAttribute('aria-label','Opcje: '+song.name);
      more.onclick=()=>trackOptions(song,playlist,i);
      line.append(more);byId(playlist?'tracks':'results').append(line);
    });
}
document.querySelector('form').onsubmit = e => { e.preventDefault(); load(byId('query').value.trim()); };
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
async function saveSong(song,list){
  const msg=byId('libraryStatus');
  if(!list||!song){msg.textContent='Wybierz playlistę i uruchom utwór.';return;}
  const key=s=>s.fileKey||s.soundcloud||s.video||s.src;
  try {
    const saved={...song};
    if(song.fileKey){if(song.file)await fileStore('put',song.fileKey,song.file);delete saved.src;delete saved.file;}
    if(list.tracks.some(s=>key(s)===key(song))){msg.textContent='Ten utwór jest już na playliście.';return;}
    list.tracks.push(saved);persist();openList();msg.textContent='Dodano do '+list.name;
  }catch{msg.textContent='Nie udało się zapisać utworu. Sprawdź wolne miejsce.';}
};
byId('saveTrack').onclick=()=>saveSong(queue[index],selected());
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

function trackOptions(song,playlist,i){
  const sheet=byId('sheet'), options=byId('options');
  byId('sheetTitle').textContent=song.name;options.replaceChildren();
  function action(label,fn){const b=document.createElement('button');b.type='button';b.textContent=label;b.onclick=()=>{sheet.close();fn();};options.append(b);}
  for(const list of playlists)action('＋ '+list.name,()=>saveSong(song,list));
  action('Utwórz playlistę z tym utworem',()=>nameSheet('Nowa playlista','',name=>{
    const list={name,tracks:[]};playlists.push(list);persist();choices();byId('lists').selectedIndex=playlists.length-1;saveSong(song,list);
  }));
  if(playlist){
    function move(to){const tracks=playlist.tracks;tracks.splice(to,0,tracks.splice(i,1)[0]);persist();openList();}
    if(i>0)action('Przesuń wyżej',()=>move(i-1));
    if(i+1<playlist.tracks.length)action('Przesuń niżej',()=>move(i+1));
    action('Usuń z tej playlisty',()=>{playlist.tracks.splice(i,1);persist();openList();});
  }
  sheet.showModal();
}
function nameSheet(title,value,save){
  const sheet=byId('sheet'),options=byId('options'),input=document.createElement('input'),ok=document.createElement('button');
  byId('sheetTitle').textContent=title;input.value=value;input.placeholder='Nazwa playlisty';input.maxLength=60;
  ok.type='button';ok.textContent='Zapisz';
  ok.onclick=()=>{if(input.value.trim()){save(input.value.trim());sheet.close();}};
  input.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();ok.click();}};
  options.replaceChildren(input,ok);sheet.showModal();input.focus();
}
byId('rename').onclick=()=>{const p=selected();if(p)nameSheet('Zmień nazwę',p.name,name=>{const i=playlists.indexOf(p);p.name=name;persist();choices();byId('lists').selectedIndex=i;openList();});};
const seek=byId('seek');
function time(s){return Math.floor(s/60)+':'+String(Math.floor(s%60)).padStart(2,'0');}
audio.ontimeupdate=()=>{if(Number.isFinite(audio.duration)&&audio.duration>0){seek.value=1000*audio.currentTime/audio.duration;byId('clock').textContent=time(audio.currentTime)+' / '+time(audio.duration);}};
seek.oninput=()=>{if(Number.isFinite(audio.duration))audio.currentTime=audio.duration*seek.value/1000;};
byId('bigPlay').onclick=()=>{if(!byId('toggle').disabled)byId('toggle').click();};
for(const event of ['pause','play','emptied'])audio.addEventListener(event,()=>{byId('bigPlay').textContent=audio.paused?'▶':'Ⅱ';byId('bigPlay').setAttribute('aria-label',audio.paused?'Odtwarzaj':'Pauza');if(event==='emptied'){seek.value=0;byId('clock').textContent='0:00';}});

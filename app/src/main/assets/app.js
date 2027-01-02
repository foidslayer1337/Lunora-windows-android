const byId = id => document.getElementById(id);
const audio = byId('audio');
const artworkRequests=new Map();
// Pictures drawn for songs without a cover. The shelf needs them while this file is still loading.
const substitutes=new Map();
const pendingCovers=new WeakMap();
const coverObserver=new IntersectionObserver(entries=>{
  for(const entry of entries){
    if(!entry.isIntersecting)continue;
    const img=entry.target, song=pendingCovers.get(img);
    coverObserver.unobserve(img);
    pendingCovers.delete(img);
    if(song)requestCover(img,song);
  }
},{rootMargin:'96px 0px'});

// Playlists live in web storage. MainActivity also keeps the newest state and daily copies in the
// app folder, because web storage writes late and can be lost or damaged.
function readStored(key) {
  try { return JSON.parse(localStorage.getItem(key)); } catch { return null; }
}
const revision = () => Number(localStorage.getItem('libraryRevision')) || 0;
const damaged = !Array.isArray(readStored('playlists'));
let kept = revision(), copyTimer, copiesReady = false;
function keep(key, value) {
  kept = Math.max(Date.now(), kept + 1);
  try {
    localStorage.setItem(key, JSON.stringify(value));
    localStorage.setItem('libraryRevision', String(kept));
  } catch { byId('status').textContent = tr('Pamięć przeglądarki jest pełna. Zmiany trafiają do kopii w aplikacji.'); }
  copyLibrary();
}
function copyLibrary(now = false) {
  clearTimeout(copyTimer);
  if (!copiesReady) return;
  const send = () => {
    copyTimer = 0;
    nativeCommand('keep', {revision:kept, state:JSON.stringify({playlists, eq6:state, look, language})});
  };
  if (now) send(); else copyTimer = setTimeout(send, 800);
}
async function restoreLibrary() {
  let saved = null;
  try { saved = await (await fetch('/kept-library')).json(); } catch { return; }
  const stored = saved?.state || {};
  if (Array.isArray(stored.playlists) && (damaged || saved.revision > revision())) {
    const added = damaged ? playlists : [];
    playlists = checkedLists(stored.playlists).concat(added);
    if (stored.eq6) { Object.assign(state, checkedEq(stored.eq6)); presetButtons(); applyEq(); drawEq(); }
    const shown = language;
    if ('language' in stored) language = checkedLanguage(stored.language);
    if (stored.look) { look = cleanLook(stored.look); applyLook(); }
    kept = Math.max(kept, saved.revision || 0);
    copiesReady = true;
    keep('playlists', playlists); keep('eq6', state); keep('look', look); keep('language', language);
    activeList = null; openList(); scheduleFeed();
    if (damaged && playlists.length) byId('status').textContent = tr('Przywrócono playlisty z kopii w aplikacji.');
    // A full web storage would bring the old language back, over and over.
    if (language !== shown && readStored('language') === language) reloadPage();
    return;
  }
  copiesReady = true;
  // The first start after an update writes the first copy.
  if (localStorage.getItem('playlists') !== null && saved?.revision !== revision()) {
    if (!revision()) keep('playlists', playlists);
    copyLibrary();
  }
}

let queue = [], index = -1, localUrl, searchVersion = 0, playVersion = 0;
// Prepare the next remote track while the current one is audible. Share even an unfinished lookup.
let startupTimer, webQueue = false;
function armStartupTimer(token, pos) {
  clearTimeout(startupTimer);
  startupTimer=setTimeout(()=>window.recoverPlayback(token,pos),15000);
}
window.recoverPlayback = (token,pos) => {
  if(!nativeToken || token!==nativeToken || index!==pos)return;
  webQueue=true;
  play(queue,index,queuePlaylist);
};
let nativeToken = '', nativeState = {}, receivedAt = 0;
function nativeCommand(command, args = {}) {
  window.LunoraMedia?.postMessage(JSON.stringify({command,...args}));
}
// The web fallback may play local blobs as well as network sources.
let webAudible=false;
function webListening(playing) {
  const song=queue[index];
  if (playing && (nativeToken || !song || audio.paused || audio.ended || audio.seeking || audio.readyState<3)) return;
  if (playing===webAudible) return;
  webAudible=playing;
  const track=playing ? {name:song.name,artist:song.artist,soundcloud:song.soundcloud,video:song.video,
    fileKey:song.fileKey,documentUri:song.documentUri,src:song.src} : undefined;
  nativeCommand('webListening',{playing,track});
}
for (const event of ['playing','seeked']) audio.addEventListener(event,()=>webListening(true));
for (const event of ['pause','waiting','seeking','ended','error','emptied']) audio.addEventListener(event,()=>webListening(false));
window.addEventListener('pagehide',()=>webListening(false));
function nativeTracks() {
  return queue.map(({name,artist,soundcloud,video,fileKey,documentUri,image,importKey,durationMs}) =>
    ({name,artist:artistName({artist}),soundcloud,video,fileKey,documentUri,image:coverUrl(image),importKey,durationMs}));
}
function nativePaint(song) {
  byId('title').textContent=byId('miniTitle').textContent=song.name;
  byId('artist').textContent=byId('miniArtist').textContent=artistName(song);
  byId('miniArtist').hidden=!song.artist;
  updateQueueButtons();highlightTrack();paintNow(song);
}
function renderNativeClock(){
  const duration=Math.max(0,nativeState.duration||0);
  const position=Math.min(duration,(nativeState.ms||0)+(nativeState.playing?performance.now()-receivedAt:0));
  for(const slider of [seek,islandSeek]){
    slider.disabled=duration<=0;
    if(!slider.matches(':active'))slider.value=duration?position/duration*1000:0;
    fillSlider(slider);
  }
  byId('clock').textContent=byId('islandTime').textContent=time(position/1000)+' / '+time(duration/1000);
}
let upcoming = null;
const streamLifetime = 4 * 60 * 1000;
async function resolveStream(id) {
  const response = await fetch('/resolve?id=' + encodeURIComponent(id));
  const result = await response.json();
  if (!result.ready) throw new Error('Stream unavailable');
  return result;
}
function prepareNext() {
  if (nativeToken || audio.paused || audio.ended) return;
  const next = queue[index + 1];
  const id = next && (next.soundcloud || next.video);
  if (!id) { upcoming = null; return; }
  if (upcoming?.id === id && Date.now() - upcoming.started < streamLifetime) return;
  upcoming = {id, started: Date.now(), result: resolveStream(id).catch(() => null)};
}
audio.addEventListener('playing', prepareNext);
audio.addEventListener('timeupdate', () => {
  if (audio.duration - audio.currentTime < 30) prepareNext();
});

let queuePlaylist = null;
function updateQueueButtons() {
  byId('prev').disabled = index <= 0;
  byId('next').disabled = index + 1 >= queue.length;
}
function highlightTrack() {
  const song = queue[index];
  const selected = activeList && queuePlaylist === activeList ? activeList.tracks.indexOf(song) : -1;
  Array.from(byId('tracks').children).forEach((line, i) => {
    line.classList.toggle('currentTrack', i === selected);
    if (i === selected) line.firstChild.setAttribute('aria-current','true');
    else line.firstChild.removeAttribute('aria-current');
  });
}
async function play(list, position, playlist = list === queue ? queuePlaylist : null) {
  const song = list[position];
  if (!song) return;
  webListening(false);
  if(list!==queue)webQueue=false;
  clearTimeout(startupTimer);
  const useNative = !webQueue && window.LunoraMedia && list.every(t => t.soundcloud || t.video || t.documentUri);
  if (useNative) {
    const same = nativeToken && (list === queue || (queuePlaylist === playlist && list.length === queue.length && list.every((t,i)=>queue[i]===t)));
    ++playVersion;
    if (!nativeToken) { audio.pause();audio.removeAttribute('src');audio.load(); }
    queue=list.slice();index=position;queuePlaylist=playlist;
    if (!same) nativeToken=String(Date.now())+'-'+playVersion;
    nativeState={wanted:true};nativePaint(song);
    armStartupTimer(nativeToken,index);
    if(same)nativeCommand('select',{index,token:nativeToken});
    else nativeCommand('queue',{tracks:nativeTracks(),index,token:nativeToken,playlist:playlist?.name||'',eq:state.enabled?state.values:[]});
    return;
  }
  if(nativeToken){nativeToken='';nativeCommand('stop');seek.disabled=false;}
  const version = ++playVersion;
  const prepared = upcoming;
  upcoming = null;
  audio.onerror = null;
  queue = list.slice(); index = position;
  queuePlaylist = playlist;
  updateQueueButtons();
  highlightTrack();
  byId('title').textContent = song.name;
  byId('artist').textContent = artistName(song);
  audio.pause();
  audio.removeAttribute('src');audio.load();
  byId('miniTitle').textContent=song.name;
  byId('miniArtist').textContent=artistName(song);
  byId('miniArtist').hidden=!song.artist;
  byId('bigPlay').disabled=byId('toggle').disabled=true;
  paintNow(song);
  let stream=song.src;
  const sourceId=song.soundcloud || song.video;
  if(sourceId){
    byId('status').textContent=tr('Łączenie ze źródłem audio…');
    try {
      const reuse = prepared?.id === sourceId && Date.now() - prepared.started < streamLifetime;
      const warm = reuse ? await prepared.result : null;
      if(version!==playVersion)return;
      const result = warm || await resolveStream(sourceId);
      if(version!==playVersion)return;
      if (warm) {
        audio.onerror = () => {
          if (version === playVersion && audio.error && audio.currentTime === 0) {
            upcoming = null;
            play(queue, index, playlist);
          }
        };
      }
      if(!song.image && result.image){song.image=result.image;paintNow(song);rememberArt(song);}
      stream=result.hls || '/listen?id='+encodeURIComponent(sourceId);
    } catch { if(version===playVersion)byId('status').textContent=tr('Źródło nie udostępniło audio. Spróbuj innego wyniku.');return; }
  }
  if (song.fileKey && !song.src) {
    try {
      const file = await fileStore('get', song.fileKey);
      if (version !== playVersion) return;
      if (!file) throw Error();
      if(localUrl) URL.revokeObjectURL(localUrl);
      localUrl = URL.createObjectURL(file);
    } catch { if(version===playVersion)byId('status').textContent=tr('Plik jest niedostępny.'); return; }
  }
  audio.src = stream || localUrl;
  byId('bigPlay').disabled=byId('toggle').disabled=false;
  if (eqContext) eqContext.resume().catch(()=>{});
  if (localUrl && localUrl !== audio.src) { URL.revokeObjectURL(localUrl); localUrl = null; }
  byId('status').textContent = '';
  audio.play().catch(() => { if (version === playVersion) byId('status').textContent = tr('Nie udało się odtworzyć nagrania. Spróbuj ponownie lub wybierz inny utwór.'); });
}
audio.onended = () => play(queue, index + 1);
byId('next').onclick = () => play(queue, index + 1);
byId('prev').onclick = () => play(queue, index - 1);
byId('file').onchange = e => {
  const file = e.target.files[0];
  if (!file) return;
  const src = URL.createObjectURL(file);
  const song={documentUri:window.pickedDocumentUri || undefined,name:file.name,artist:'Z telefonu',src,file,fileKey:[file.name,file.size,file.lastModified].join('|')};
  play([song],0);
  if(window.localArtKey)fetch('/local-art?key='+encodeURIComponent(window.localArtKey)).then(r=>r.json()).then(data=>{
    playbackDuration(song,data.durationMs);
    for (const field of ['name','artist','genre']) if (data[field]) song[field]=data[field];
    if(data.image){song.image=data.image;rememberArt(song);}
    for(const list of playlists)for(const saved of list.tracks)if(saved.fileKey===song.fileKey){
      saved.name=song.name;saved.artist=song.artist;if(song.genre)saved.genre=song.genre;
    }
    if(data.name||data.artist||data.genre){persist();if(activeList)openList();}
    if(queue[index]===song)nativePaint(song);
  }).catch(()=>{});
  localUrl = src;
  e.target.value = '';
};
async function load(query) {
  const version = ++searchVersion;
  feedHome=!query;byId('discovery').hidden=!feedHome;
  if(feedHome)scheduleFeed();else stopDiscovery();
  const pid=playlistId(query);
  if(pid){await importPlaylist(pid);return;}
  clearCovers(byId('results'));
  byId('heading').textContent=query?tr('Wyniki · SoundCloud'):'';
  byId('status').textContent=query?tr('Szukam…'):'';
  if(!query)return;
  try {
    const spotify=query.match(/^(?:https:\/\/open\.spotify\.com\/(?:intl-[a-z]+\/)?track\/|spotify:track:)([a-zA-Z0-9]{22})(?:[?#].*)?$/);
    if(spotify){
      const meta=await (await fetch('/spotify?id='+spotify[1])).json();
      if(version!==searchVersion)return;
      if(!meta.title)throw Error();
      query=meta.title;
      byId('heading').textContent=tr('Wersje na SoundCloud · ')+query;
    }
    const songs=await (await fetch('/catalog?q='+encodeURIComponent(query))).json();
    if(version!==searchVersion)return;
    if(!Array.isArray(songs))throw Error();
    rememberDurations(songs);
    byId('status').textContent=songs.length?'':tr('Brak wyników. Spróbuj podać sam tytuł.');
    renderSongs(songs);
  } catch { if(version===searchVersion) byId('status').textContent=tr('Źródło nie odpowiedziało. Spróbuj ponownie za chwilę.'); }
}
function renderSongs(songs, playlist, container = byId(playlist?'tracks':'results')) {
    songs.forEach((song, i) => {
      const row = document.createElement('button');
      const art=document.createElement('img');art.loading='lazy';drawCover(art,song);
      const label = document.createElement('span'), name = document.createElement('strong'), artist = document.createElement('small');
      name.textContent = song.name; artist.textContent = artistName(song);
      const length=document.createElement('time');length.className='trackDuration';
      attachDuration(length,song);
      label.append(name, artist); row.append(art, label, length);
      row.onclick = () => {
        if (playlist?.shuffle) {
          play([song, ...shuffled(songs.filter((_, n) => n !== i))], 0, playlist);
        } else play(songs, i, playlist);
      };
      const line=document.createElement('div');line.className='songline';line.append(row);
      const more=document.createElement('button');more.className='more';more.textContent='•••';
      more.setAttribute('aria-label',tr('Opcje: ')+song.name);
      more.onclick=()=>trackOptions(song,playlist,i);
      line.append(more);container.append(line);
    });
}
document.querySelector('.searchbox').onsubmit = e => { e.preventDefault(); load(byId('query').value.trim()); };
byId('query').addEventListener('input',()=>{if(!byId('query').value.trim())load('');});
byId('refreshFeed').onclick=()=>refreshFeed(true);

function checkedLists(value){
  return Array.isArray(value)?value.filter(l=>l&&typeof l.name==='string').map(l=>({...l,tracks:Array.isArray(l.tracks)?l.tracks.filter(Boolean):[]})):[];
}
let playlists = checkedLists(readStored('playlists'));
function persist(updateFeed=true){ keep('playlists',playlists); if(updateFeed)scheduleFeed(); }
let activeList=null;
function summary(list){
  const minutes=Math.round(list.tracks.reduce((sum,t)=>sum+durationMs(t.durationMs),0)/60000);
  return songCount(list.tracks.length)+(minutes?' · '+(minutes>=60?Math.floor(minutes/60)+' h '+minutes%60:minutes)+' min':'');
}
function choices(){
  const shelf=byId('libraryCards');clearCovers(shelf);
  for(const list of playlists){
    const card=document.createElement('button');card.className='playlistCard';
    const art=document.createElement('img');art.loading='lazy';art.dataset.large='1';drawCover(art,list.tracks.find(t=>t.image)||{name:list.name});
    const label=document.createElement('strong'),count=document.createElement('small');
    label.textContent=list.name;count.textContent=summary(list);
    card.append(art,label,count);card.onclick=()=>{activeList=list;openList();};shelf.append(card);
  }
  if(!playlists.length)shelf.textContent=tr('Utwórz pierwszą playlistę.');
}
function selected(){return activeList;}
function openList(){
  byId('detail').hidden=!activeList;byId('shelf').hidden=!!activeList;clearCovers(byId('tracks'));
  // Cards are drawn when the shelf shows, not on every change inside a playlist.
  if(!activeList){choices();return;}
  clearCovers(byId('libraryCards'));
  byId('playlistInfo').textContent=summary(activeList);
  byId('playList').disabled=!activeList.tracks.length;
  byId('playlistTitle').textContent=activeList.name;
  byId('libraryStatus').textContent=activeList.tracks.length?'':tr('Playlista jest pusta.');
  renderSongs(activeList.tracks,activeList);
  highlightTrack();
  byId('shuffle').setAttribute('aria-checked', String(!!activeList.shuffle));
  byId('shuffle').disabled=!activeList.tracks.length;
  const missing=activeList.missing||[];
  byId('misses').hidden=!missing.length;
  byId('missingTitle').textContent=tr('Bez dopasowania · ')+missing.length;
  byId('missingRows').replaceChildren(...missing.map(t=>{
    const link=document.createElement('a');link.textContent=t.artist+' · '+t.name+' ↗';
    const length=document.createElement('time');length.className='trackDuration';paintDuration(length,durationMs(t.durationMs));link.append(length);
    link.href='https://open.spotify.com/track/'+encodeURIComponent(t.id);return link;
  }));
}
function backToShelf(){
  if(byId('libraryPage').hidden || !activeList || byId('sheet').open)return false;
  activeList=null;openList();return true;
}
function goBack(){
  if(byId('sheet').open){byId('sheet').close();return true;}
  if(document.body.classList.contains('cinema')){showCinema(false);return true;}
  return backToShelf() || backToFeed();
}
function backToFeed(){
  if(byId('searchPage').hidden || feedHome || byId('sheet').open)return false;
  byId('query').value='';load('');window.scrollTo(0,0);return true;
}
byId('backShelf').onclick=backToShelf;
byId('newList').onclick=()=>nameSheet(tr('Nowa playlista'),'',name=>{playlists.push({name,tracks:[]});persist();choices();});
byId('playList').onclick=()=>{
  if(!activeList?.tracks.length)return;
  play(activeList.shuffle?shuffled(activeList.tracks):activeList.tracks,0,activeList);
};
byId('dropList').onclick=()=>{
  const list=activeList,sheet=byId('sheet'),drop=document.createElement('button');
  if(!list)return;
  byId('sheetTitle').textContent=tr('Usunąć „')+list.name+'”?';
  drop.type='button';drop.textContent=tr('Usuń playlistę');
  drop.onclick=()=>{sheet.close();playlists=playlists.filter(p=>p!==list);persist();if(activeList===list)activeList=null;openList();};
  byId('options').replaceChildren(drop);sheet.showModal();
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
  if(!list||!song){msg.textContent=tr('Wybierz playlistę i uruchom utwór.');return;}
  const key=s=>s.fileKey||s.soundcloud||s.video||s.src;
  try {
    const saved={...song};
    if(song.fileKey){if(song.file)await fileStore('put',song.fileKey,song.file);delete saved.src;delete saved.file;}
    if(list.tracks.some(s=>key(s)===key(song))){msg.textContent=tr('Ten utwór jest już na playliście.');return;}
    list.tracks.push(saved);persist();openList();msg.textContent=tr('Dodano do ')+list.name;
  }catch{msg.textContent=tr('Nie udało się zapisać utworu. Sprawdź wolne miejsce.');}
};
byId('saveTrack').onclick=()=>saveSong(queue[index],selected());
choices();openList();
let eqContext,filters=[],headroom;
const hz=[60,150,400,1000,2400,15000], labels=['60 Hz','150 Hz','400 Hz','1 kHz',tr('2,4 kHz'),'15 kHz'];
const limit=v=>Math.max(-12,Math.min(12,Number(v)||0));
const old=Array.isArray(readStored('eq'))?readStored('eq'):[0,0,0];
function checkedEq(value){
  const values=Array.isArray(value?.values)&&value.values.length===6?value.values:[old[0],old[0],old[1],old[1],old[2],old[2]];
  return {enabled:value?.enabled!==false,values:values.map(limit),name:String(value?.name||'Ręcznie'),
    custom:Array.isArray(value?.custom)?value.custom.filter(c=>Array.isArray(c)&&Array.isArray(c[1])&&c[1].length===6):[]};
}
const state=checkedEq(readStored('eq6'));
const defaults=[['Płasko',[0,0,0,0,0,0]],['Bas',[6,4,1,0,-1,0]],['Wokal',[-3,-2,2,4,3,0]],['Hip-hop',[5,3,-2,1,-1,4]]];
const inputs=[];
function saveEq(){keep('eq6',state);}
function setupEq(){
  if(eqContext)return;
  eqContext=new AudioContext();headroom=eqContext.createGain();
  eqContext.createMediaElementSource(audio).connect(headroom);
  let node=headroom;
  hz.forEach((f,i)=>{const band=eqContext.createBiquadFilter();band.frequency.value=f;
    band.type=i===0?'lowshelf':i===5?'highshelf':'peaking';band.Q.value=1;
    node.connect(band);node=band;filters.push(band);});
  node.connect(eqContext.destination);applyEq();
}
function applyEq(){
  if(!eqContext)return;
  const values=state.enabled?state.values:hz.map(()=>0);
  headroom.gain.setTargetAtTime(10**(-Math.max(0,...values)/20),eqContext.currentTime,.018);
  filters.forEach((band,i)=>band.gain.setTargetAtTime(values[i],eqContext.currentTime,.018));
}
audio.crossOrigin='anonymous';
audio.addEventListener('play',()=>{if(state.enabled&&state.values.some(Boolean))setupEq();if(eqContext)eqContext.resume().catch(()=>{});});
function editEq(){
  if(nativeToken){nativeCommand('eq',{eq:state.enabled?state.values:[]});drawEq();saveEq();return;}
  if(!audio.paused){setupEq();eqContext.resume().catch(()=>{});}
  applyEq();drawEq();saveEq();
}
function presetButtons(){
  const box=byId('presets');box.replaceChildren();
  for(const [name,values] of [...defaults,...state.custom]){
    const b=document.createElement('button');b.textContent=defaults.some(([n])=>n===name)?tr(name):name;b.dataset.preset=name;
    b.onclick=()=>{state.values=values.slice();state.enabled=true;state.name=name;editEq();};box.append(b);
  }
}
function drawEq(){
  const canvas=byId('curve'),w=canvas.clientWidth,h=canvas.clientHeight;
  const toggle=byId('eqSwitch');toggle.setAttribute('aria-checked',String(state.enabled));
  byId('graph').classList.toggle('bypass',!state.enabled);
  inputs.forEach((b,i)=>{b.style.top=((12-state.values[i])/24*100)+'%';b.setAttribute('aria-valuenow',state.values[i]);b.disabled=!state.enabled;});
  for(const b of byId('presets').children)b.setAttribute('aria-pressed',String(b.dataset.preset===state.name));
  if(!w||!h)return;
  const scale=window.devicePixelRatio||1;canvas.width=Math.round(w*scale);canvas.height=Math.round(h*scale);
  const ctx=canvas.getContext('2d');ctx.scale(scale,scale);
  const x=i=>i*w/5,y=i=>(12-state.values[i])*h/24;
  ctx.strokeStyle='#ffffff20';ctx.lineWidth=1;
  for(let i=0;i<6;i++){ctx.beginPath();ctx.moveTo(x(i),0);ctx.lineTo(x(i),h);ctx.stroke();}
  ctx.beginPath();ctx.moveTo(0,h/2);ctx.lineTo(w,h/2);ctx.stroke();
  ctx.beginPath();ctx.moveTo(0,y(0));
  for(let i=1;i<6;i++){const mid=(x(i)+x(i-1))/2;ctx.bezierCurveTo(mid,y(i-1),mid,y(i),x(i),y(i));}
  ctx.strokeStyle=mintInk(1);ctx.lineWidth=3;ctx.stroke();
  ctx.lineTo(w,h);ctx.lineTo(0,h);ctx.closePath();
  const grad=ctx.createLinearGradient(0,0,0,h);grad.addColorStop(0,mintInk(.42));grad.addColorStop(1,mintInk(0));ctx.fillStyle=grad;ctx.fill();
}
function changeBand(i,v){state.values[i]=limit(Math.round(v));state.name='Ręcznie';byId('eqValue').textContent=labels[i]+' · '+state.values[i]+' dB';editEq();}
labels.forEach((name,i)=>{
  const b=document.createElement('button');b.setAttribute('role','slider');b.setAttribute('aria-label',name);
  b.setAttribute('aria-valuemin','-12');b.setAttribute('aria-valuemax','12');b.style.left=(i*20)+'%';
  b.onkeydown=e=>{if(['ArrowUp','ArrowDown','ArrowRight','ArrowLeft'].includes(e.key)){e.preventDefault();changeBand(i,state.values[i]+(['ArrowUp','ArrowRight'].includes(e.key)?1:-1));}};
  inputs.push(b);byId('handles').append(b);
  const t=document.createElement('span');t.textContent=name;t.style.left=(20*i)+'%';byId('ticks').append(t);
});
let dragged=-1;
const graph=byId('graph');
function drag(e){if(dragged<0)return;const rect=graph.getBoundingClientRect();changeBand(dragged,12-24*(e.clientY-rect.top)/rect.height);}
graph.onpointerdown=e=>{if(!state.enabled)return;const rect=graph.getBoundingClientRect();dragged=Math.min(5,Math.max(0,Math.round((e.clientX-rect.left)*5/rect.width)));graph.setPointerCapture(e.pointerId);drag(e);};
graph.onpointermove=drag;graph.onlostpointercapture=()=>dragged=-1;
byId('eqSwitch').onclick=()=>{state.enabled=!state.enabled;editEq();};
byId('resetEq').onclick=()=>{state.values=[0,0,0,0,0,0];state.name='Płasko';byId('eqValue').textContent='0 dB';editEq();};
byId('saveEq').onclick=()=>nameSheet(tr('Zapisz preset'),'',name=>{
  if(defaults.some(([n])=>n===name||english[n]===name))name+=tr(' (własny)');
  state.custom=state.custom.filter(([n])=>n!==name);state.custom.push([name,state.values.slice()]);state.name=name;presetButtons();editEq();
});
presetButtons();drawEq();new ResizeObserver(drawEq).observe(graph);

let statsTimer, statsRequest;
async function refreshStats() {
  clearTimeout(statsTimer);
  if (document.hidden || byId('statsPage').hidden) {
    statsRequest?.abort();statsRequest=null;return;
  }
  if (statsRequest) return;
  const request=new AbortController();statsRequest=request;
  try {
    const data=await (await fetch('/listening-stats',{cache:'no-store',signal:request.signal})).json();
    if (request.signal.aborted) return;
    if (!Number.isFinite(data.totalMs)) throw Error('stats');
    const minutes=Math.floor(data.totalMs/60000);
    byId('statMinutes').textContent=data.totalMs>0 && !minutes ? '<1' : minutes.toLocaleString(inEnglish?'en-US':'pl-PL');
    byId('statTrack').textContent=data.favorite?.name || tr('Jeszcze tu cicho');
    byId('statArtist').textContent=artistName(data.favorite);
    byId('statTrackTime').textContent=data.favorite ? tr('Czas słuchania · ')+durationText(data.favorite.ms)
      : tr('Włącz muzykę, a pojawi się tu Twój faworyt.');
    byId('statsStatus').textContent='';
  } catch { if(!request.signal.aborted)byId('statsStatus').textContent=tr('Nie udało się odczytać statystyk.'); }
  finally {
    if (statsRequest===request) {statsRequest=null;statsTimer=setTimeout(refreshStats,5000);}
  }
}
// The drop behind the tabs swells while it flows to the next one.
function flowTab(){tabBar.classList.remove('flow');requestAnimationFrame(()=>tabBar.classList.add('flow'));}
function showPage(id){ if(id!=='playerPage')showCinema(false);if(byId(id).hidden)flowTab();tabBar.style.setProperty('--tab',pageTabs.findIndex(t=>t.dataset.page===id)); for(const tab of document.querySelectorAll('[data-page]')){const active=tab.dataset.page===id;byId(tab.dataset.page).hidden=!active;if(active)tab.setAttribute('aria-current','page');else tab.removeAttribute('aria-current');} window.scrollTo(0,0);refreshStats();if(id==='searchPage')scheduleFeed();else stopDiscovery(); }
const tabBar = byId('tabs');
const pageTabs = Array.from(tabBar.querySelectorAll('[data-page]'));
function activateTab(tab) {
  if (tab.dataset.page === 'libraryPage') {
    activeList = null;
    openList();
  }
  showPage(tab.dataset.page);
}
for (const tab of pageTabs) tab.onclick = () => activateTab(tab);

let tabGesture = null;
let suppressTabClick = false;
function tabPosition(x, bounds) {
  return Math.max(0, Math.min(pageTabs.length - 1, (x - bounds.left) * pageTabs.length / bounds.width - 0.5));
}
tabBar.addEventListener('pointerdown', event => {
  if (!event.isPrimary || event.button !== 0) return;
  suppressTabClick = false;
  tabGesture = {id: event.pointerId, x: event.clientX, y: event.clientY, bounds: tabBar.getBoundingClientRect(), dragging: false};
});
tabBar.addEventListener('pointermove', event => {
  const gesture = tabGesture;
  if (!gesture || gesture.id !== event.pointerId) return;
  if (!gesture.dragging) {
    const dx = Math.abs(event.clientX - gesture.x), dy = Math.abs(event.clientY - gesture.y);
    if (dy > dx && dy > 6) { tabGesture = null; return; }
    if (dx < 5) return;
    gesture.dragging = true;
    tabBar.setPointerCapture(event.pointerId);
    tabBar.classList.add('dragging');
  }
  const position = tabPosition(event.clientX, gesture.bounds);
  tabBar.style.setProperty('--finger', (100 * position) + '%');
  pageTabs.forEach((tab, i) => tab.classList.toggle('underFinger', i === Math.round(position)));
});
function finishTabGesture(event) {
  // Transferring implicit touch capture from the pressed button to the bar
  // bubbles the button's lostpointercapture before the next pointermove.
  if (event.type === 'lostpointercapture' && event.target !== tabBar) return;
  const gesture = tabGesture;
  if (!gesture || gesture.id !== event.pointerId) return;
  tabGesture = null;
  if (!gesture.dragging) return;
  suppressTabClick = true;
  if (event.type === 'pointerup') activateTab(pageTabs[Math.round(tabPosition(event.clientX, gesture.bounds))]);
  tabBar.classList.remove('dragging');
  tabBar.style.removeProperty('--finger');
  pageTabs.forEach(tab => tab.classList.remove('underFinger'));
}
for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) tabBar.addEventListener(type, finishTabGesture);
tabBar.addEventListener('click', event => {
  if (suppressTabClick && event.detail > 0) {
    event.stopImmediatePropagation();
    event.preventDefault();
    suppressTabClick = false;
  }
}, true);
byId('now').onclick=()=>showPage('playerPage');
byId('toggle').onclick=()=>nativeToken?nativeCommand(nativeState.wanted?'pause':'resume'):audio.paused?audio.play().catch(()=>byId('status').textContent=tr('Nie udało się wznowić.')):audio.pause();
// The same player without the rest of the app and without system bars.
function showCinema(on){
  if(document.body.classList.contains('cinema')===on)return;
  document.body.classList.toggle('cinema',on);
  byId('cinema').setAttribute('aria-pressed',String(on));
  byId('cinema').setAttribute('aria-label',on?tr('Zamknij pełny ekran'):tr('Pełny ekran'));
  nativeCommand('immersive',{on});
}
byId('cinema').onclick=()=>showCinema(!document.body.classList.contains('cinema'));
document.addEventListener('keydown',e=>{if(e.key==='Escape')showCinema(false);});
function glyph(button,playing){button.querySelector('use').setAttribute('href',playing?'#i-pause':'#i-play');}
function syncButton(){if(nativeToken)return;glyph(byId('toggle'),!audio.paused);byId('toggle').setAttribute('aria-label',audio.paused?tr('Odtwarzaj'):tr('Pauza'));}
audio.addEventListener('play',syncButton);audio.addEventListener('pause',syncButton);

function trackOptions(song,playlist,i){
  const sheet=byId('sheet'), options=byId('options');
  byId('sheetTitle').textContent=song.name;options.replaceChildren();
  function action(label,fn){const b=document.createElement('button');b.type='button';b.textContent=label;b.onclick=()=>{sheet.close();fn();};options.append(b);}
  for(const list of playlists)action('＋ '+list.name,()=>saveSong(song,list));
  action(tr('Utwórz playlistę z tym utworem'),()=>nameSheet(tr('Nowa playlista'),'',name=>{
    const list={name,tracks:[]};playlists.push(list);persist();choices();saveSong(song,list);
  }));
  if(playlist){
    function move(to){const tracks=playlist.tracks;tracks.splice(to,0,tracks.splice(i,1)[0]);persist();openList();}
    if(i>0)action(tr('Przesuń wyżej'),()=>move(i-1));
    if(i+1<playlist.tracks.length)action(tr('Przesuń niżej'),()=>move(i+1));
    action(tr('Usuń z tej playlisty'),()=>{playlist.tracks.splice(i,1);persist();openList();});
  }
  sheet.showModal();
}
function nameSheet(title,value,save){
  const sheet=byId('sheet'),options=byId('options'),input=document.createElement('input'),ok=document.createElement('button');
  byId('sheetTitle').textContent=title;input.value=value;input.placeholder=title;input.setAttribute('aria-label',title);input.maxLength=60;
  ok.type='button';ok.className='primary';ok.textContent=tr('Zapisz');
  ok.onclick=()=>{if(input.value.trim()){save(input.value.trim());sheet.close();}};
  input.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();ok.click();}};
  options.replaceChildren(input,ok);sheet.showModal();input.focus();
}
byId('rename').onclick=()=>{const p=selected();if(p)nameSheet(tr('Zmień nazwę'),p.name,name=>{const i=playlists.indexOf(p);p.name=name;persist();openList();});};
const seek=byId('seek');
function time(s){return Math.floor(s/60)+':'+String(Math.floor(s%60)).padStart(2,'0');}
audio.ontimeupdate=()=>{if(nativeToken)return;if(Number.isFinite(audio.duration)&&audio.duration>0){seek.value=1000*audio.currentTime/audio.duration;fillSlider(seek);byId('clock').textContent=time(audio.currentTime)+' / '+time(audio.duration);}};
seek.oninput=()=>{fillSlider(seek);if(nativeToken){nativeCommand('seek',{ms:nativeState.duration*seek.value/1000});return;}if(Number.isFinite(audio.duration))audio.currentTime=audio.duration*seek.value/1000;};
byId('bigPlay').onclick=()=>{if(!byId('toggle').disabled)byId('toggle').click();};
for(const event of ['pause','play','emptied'])audio.addEventListener(event,()=>{if(nativeToken)return;glyph(byId('bigPlay'),!audio.paused);byId('bigPlay').setAttribute('aria-label',audio.paused?tr('Odtwarzaj'):tr('Pauza'));if(event==='emptied'){seek.value=0;fillSlider(seek);byId('clock').textContent='0:00';}});

function substitute(song){
  const key=(song.artist||'')+' '+(song.name||'Lunora');let hue=0;
  if(substitutes.has(key))return substitutes.get(key);
  for(const ch of key)hue=(hue*31+ch.codePointAt(0))%360;
  const canvas=document.createElement('canvas');canvas.width=192;canvas.height=192;
  const ctx=canvas.getContext('2d'),g=ctx.createLinearGradient(0,0,175,192);
  g.addColorStop(0,'hsl('+hue+',65%,64%)');g.addColorStop(1,'hsl('+((hue+80)%360)+',45%,20%)');
  ctx.fillStyle=g;ctx.fillRect(0,0,192,192);
  ctx.strokeStyle='#ffffff42';ctx.lineWidth=2;
  for(let n=0;n<12;n++){ctx.beginPath();ctx.arc(155,20,20+n*9,0,2*Math.PI);ctx.stroke();}
  ctx.fillStyle='white';ctx.font='bold 54px sans-serif';ctx.fillText(Array.from(song.name||'♫').slice(0,2).join('').toUpperCase(),14,168);
  const picture=canvas.toDataURL('image/jpeg',.8);
  substitutes.set(key,picture);
  if(substitutes.size>80)substitutes.delete(substitutes.keys().next().value);
  return picture;
}
function coverUrl(src, small=false){
  if(!src || !/^https:\/\/[\w.-]+\.sndcdn\.com\//i.test(src))return src;
  return src.replace(/-(original|t\d+x\d+|large|crop)\.(jpg|jpeg|png)(?=[?#]|$)/i,small?'-large.jpg':'-t300x300.jpg');
}
function clearCovers(container){
  forgetTimes(container);
  for(const img of container.querySelectorAll('img[loading="lazy"]'))coverObserver.unobserve(img);
  container.replaceChildren();
}
function requestCover(img,song){
  let request=artworkRequests.get(song.soundcloud);
  if(!request){
    request=fetch('/art?id='+encodeURIComponent(song.soundcloud)).then(r=>r.json()).then(data=>coverUrl(data.thumbnail_url)||'').catch(()=>'');
    artworkRequests.set(song.soundcloud,request);
    if(artworkRequests.size>180)artworkRequests.delete(artworkRequests.keys().next().value);
  }
  request.then(image=>{
    if(image.startsWith('https://') && img.dataset.track===song.soundcloud){
      song.image=image;
      img.src=coverUrl(image,img.loading==='lazy'&&!img.dataset.large);
    }
  });
}
function drawCover(img,song){
  img.alt='';img.hidden=false;
  const lazy=img.loading==='lazy', small=lazy && !img.dataset.large;
  img.dataset.track=song.soundcloud||'';
  const url=coverUrl(song.image,small) || (song.video?'https://i.ytimg.com/vi/'+encodeURIComponent(song.video)+(small?'/default.jpg':'/hqdefault.jpg'):'');
  img.onerror=()=>{img.onerror=null;img.src=substitute(song);};
  img.src=url || (lazy && song.soundcloud?'mark.svg':substitute(song));
  if(url || !song.soundcloud)return;
  if(lazy){pendingCovers.set(img,song);coverObserver.observe(img);}
  else requestCover(img,song);
}
byId('cover').addEventListener('load', () => lightRoom(byId('cover').currentSrc));
function paintNow(song){
  for(const id of ['cover','miniArt','islandArt'])drawCover(byId(id),song);
  byId('island').hidden=false;byId('islandName').textContent=song.name;
}
function rememberArt(song){
  const key=t=>t.fileKey||t.soundcloud||t.video||t.src;
  let changed=false;
  for(const list of playlists)for(const t of list.tracks)if(!t.image && key(t)===key(song)){t.image=song.image;changed=true;}
  if(changed){try{persist();}catch{}openList();}
}
const islandSeek=byId('islandSeek');
window.seekFromSystem=ms=>{
  if(nativeToken){nativeCommand('seek',{ms});return;}
  if(Number.isFinite(audio.duration)&&audio.duration>0){
    audio.currentTime=Math.max(0,Math.min(audio.duration,ms/1000));publishMedia();
  }
};
function islandClock(){if(nativeToken){renderNativeClock();return;}const d=audio.duration;islandSeek.disabled=!Number.isFinite(d)||d<=0;
  if(!islandSeek.matches(':active'))islandSeek.value=islandSeek.disabled?0:1000*audio.currentTime/d;
  fillSlider(islandSeek);
  byId('islandTime').textContent=time(audio.currentTime||0)+' / '+time(Number.isFinite(d)?d:0);}
islandSeek.oninput=()=>window.seekFromSystem(nativeToken?nativeState.duration*islandSeek.value/1000:audio.duration*islandSeek.value);
for(const event of ['timeupdate','durationchange','emptied'])audio.addEventListener(event,islandClock);
byId('island').onclick=()=>{const p=byId('islandPanel');p.hidden=!p.hidden;byId('island').setAttribute('aria-expanded',String(!p.hidden));islandClock();};
byId('fullPlayer').onclick=()=>{byId('islandPanel').hidden=true;byId('island').setAttribute('aria-expanded','false');showPage('playerPage');};
byId('islandArt').addEventListener('load',publishMedia);
function publishMedia(){
  if(nativeToken)return;
  const song=queue[index];if(!song)return;
  document.body.classList.toggle('playing',!audio.paused);
  window.LunoraMedia?.postMessage(JSON.stringify({active:!!audio.currentSrc&&!audio.ended,playing:!audio.paused,
    art:byId('islandArt').currentSrc||'',seekable:Number.isFinite(audio.duration)&&audio.duration>0,
    name:song.name,artist:artistName(song),prev:index>0,next:index+1<queue.length,
    position:Math.round(audio.currentTime*1000),duration:Math.round((audio.duration||0)*1000)}));
}
for(const event of ['playing','pause','seeked','ended','emptied','durationchange'])audio.addEventListener(event,publishMedia);

function playlistId(value){
  const m=value.trim().match(/^(?:https:\/\/open\.spotify\.com\/(?:intl-[a-z]+\/)?(?:embed\/)?playlist\/|spotify:playlist:)([a-zA-Z0-9]{22})(?:\/?[?#].*|\/)?$/);
  return m&&m[1];
}
function shuffled(tracks){
  const result=tracks.slice();
  for(let i=result.length-1;i>0;i--){const j=Math.floor(Math.random()*(i+1));[result[i],result[j]]=[result[j],result[i]];}
  return result;
}
byId('shuffle').onclick = () => {
  if (!activeList?.tracks.length) return;
  activeList.shuffle = !activeList.shuffle;
  persist();
  byId('shuffle').setAttribute('aria-checked', String(activeList.shuffle));
  if (queuePlaylist !== activeList) return;
  const song = queue[index];
  if (activeList.shuffle) {
    queue = [...queue.slice(0, index + 1), ...shuffled(queue.slice(index + 1))];
  } else {
    const position = activeList.tracks.indexOf(song);
    if (position < 0) return;
    queue = activeList.tracks.slice();
    index = position;
  }
  updateQueueButtons();
  if(nativeToken)nativeCommand('reorder',{token:nativeToken,tracks:nativeTracks(),index});
  else {prepareNext();publishMedia();}
};
function tokens(value){return (value||'').normalize('NFKD').toLowerCase().replace(/\p{M}/gu,'').match(/[\p{L}\p{N}]+/gu)||[];}
function matchTrack(t,results){
  const title=tokens(t.name),artist=tokens(t.artist.split(/[,;·]/)[0]);
  if(!title.length||!artist.length)return null;
  let best=null,high=-1;
  for(const s of results){
    const words=tokens(s.name),all=new Set([...words,...tokens(s.artist)]);
    if(!title.every(w=>words.includes(w))||!artist.every(w=>all.has(w)))continue;
    if(['remix','cover','slowed','sped','instrumental','nightcore','live','edit'].some(w=>words.includes(w)!==title.includes(w)))continue;
    const score=title.length/words.length+(tokens(s.artist).join(' ')===artist.join(' ')?1:0);
    if(score>high){best=s;high=score;}
  }
  return best;
}
let importing=false,stopRequested=false;
byId('stopImport').onclick=()=>{stopRequested=true;byId('stopImport').disabled=true;};
byId('importForm').onsubmit=e=>{e.preventDefault();const id=playlistId(byId('playlistUrl').value);
  if(id)importPlaylist(id);else byId('status').textContent=tr('Wklej link open.spotify.com/playlist/…');};
async function importPlaylist(id){
  if(importing)return;
  importing=true;stopRequested=false;
  const panel=byId('importProgress'),label=byId('importText'),meter=byId('importMeter'),stop=byId('stopImport');
  panel.hidden=false;stop.disabled=false;stop.hidden=false;meter.removeAttribute('value');
  label.textContent=tr('Odczytuję publiczny podgląd Spotify…');
  let list=playlists.find(p=>p.spotifyId===id);
  try{
    const meta=await (await fetch('/playlist?id='+id)).json();
    if(!meta.tracks?.length)throw Error(tr('Podgląd Spotify nie zwrócił utworów. Sprawdź, czy playlista jest publiczna.'));
    if(!list){list={name:meta.name,spotifyId:id,tracks:[],missing:[],imported:[]};playlists.push(list);}
    list.missing=list.missing||[];list.imported=list.imported||[];
    meter.max=meta.tracks.length;meter.value=0;
    const seen=new Map();
    for(let i=0;i<meta.tracks.length&&!stopRequested;i++){
      const t=meta.tracks[i],n=seen.get(t.id)||0;seen.set(t.id,n+1);
      const key=t.id+'#'+n;meter.value=i;
      if(list.imported.includes(key)){meter.value=i+1;continue;}
      label.textContent=(i+1)+' / '+meta.tracks.length+' · '+t.artist+' — '+t.name;
      const candidates=await (await fetch('/catalog?q='+encodeURIComponent((t.artist+' '+t.name).slice(0,200)))).json();
      if(!Array.isArray(candidates))throw Error(tr('SoundCloud nie odpowiada. Wklej link ponownie, żeby wznowić.'));
      const song=matchTrack(t,candidates);
      list.missing=list.missing.filter(m=>m.key!==key);
      if(song){list.tracks.push({...song,importKey:key});list.imported.push(key);}
      else list.missing.push({...t,key});
      persist();meter.value=i+1;
    }
    label.textContent=(stopRequested?tr('Zatrzymano. '):tr('Import zakończony. '))+tr('Odczytano z podglądu: ')+meta.tracks.length+tr('. Dopasowane: ')+list.imported.length+tr('. Bez dopasowania: ')+list.missing.length+'.';
  }catch(e){label.textContent=e.message||tr('Nie udało się zaimportować playlisty.');}
  finally{importing=false;stop.hidden=true;if(list){activeList=list;openList();showPage('libraryPage');}}
}

// Keep horizontal track gestures inside the mini player; taps still open the player.
const mini = document.querySelector('.mini');
let swipe = null;
let blockMiniTap = false;
mini.addEventListener('pointerdown', e => {
  if (!e.isPrimary || e.button !== 0 || e.target.closest('#toggle') || index < 0) return;
  blockMiniTap = false;
  swipe = {id:e.pointerId, x:e.clientX, y:e.clientY, version:playVersion, moving:false};
});
mini.addEventListener('pointermove', e => {
  if (!swipe || swipe.id !== e.pointerId) return;
  const dx = e.clientX - swipe.x, dy = e.clientY - swipe.y;
  if (!swipe.moving) {
    if (Math.abs(dy) > 8 && Math.abs(dy) > Math.abs(dx)) { swipe = null; return; }
    if (Math.abs(dx) < 8) return;
    mini.setPointerCapture(e.pointerId);
    swipe.moving = true;
    mini.classList.add('swiping');
  }
  byId('now').style.transform = 'translateX('+Math.max(-36,Math.min(36,dx/3))+'px)';
});
function endMiniSwipe(e) {
  if (e.type === 'lostpointercapture' && e.target !== mini) return;
  if (!swipe || swipe.id !== e.pointerId) return;
  const gesture = swipe;
  swipe = null;
  if (!gesture.moving) return;
  blockMiniTap = true;
  mini.classList.remove('swiping');
  byId('now').style.removeProperty('transform');
  const dx = e.clientX - gesture.x;
  if (e.type === 'pointerup' && gesture.version === playVersion && Math.abs(dx) >= 42) {
    play(queue, index + (dx < 0 ? 1 : -1));
  }
}
for (const type of ['pointerup','pointercancel','lostpointercapture']) mini.addEventListener(type,endMiniSwipe);
mini.addEventListener('click', e => {
  if (blockMiniTap && e.detail && !e.target.closest('#toggle')) {
    e.preventDefault(); e.stopImmediatePropagation(); blockMiniTap = false;
  }
},true);

window.nativeUpdate = data => {
  if (!data.token || webQueue) return;
  if (!nativeToken && data.tracks) {
    nativeToken=data.token;
    queuePlaylist=playlists.find(p=>p.name===data.playlist)||null;
    const available=queuePlaylist?.tracks.slice()||[];
    queue=data.tracks.map(t=>{
      const key=s=>s.importKey||s.soundcloud||s.video||s.fileKey;
      const n=available.findIndex(s=>key(s)===key(t));
      return n<0?t:available.splice(n,1)[0];
    });
    index=-1;
  }
  if(nativeToken!==data.token || !queue[data.index])return;
  if(index!==data.index){index=data.index;++playVersion;nativePaint(queue[index]);}
  if(data.error){window.recoverPlayback(nativeToken,index);return;}
  if(data.playing || !data.wanted)clearTimeout(startupTimer);
  else if(!data.ready && (data.index!==nativeState.index || !nativeState.wanted))armStartupTimer(nativeToken,index);
  nativeState=data;receivedAt=performance.now();
  if(data.ready)playbackDuration(queue[index],data.duration);
  byId('status').textContent=data.error || (data.wanted && !data.ready?tr('Łączenie ze źródłem audio…'):'');
  document.body.classList.toggle('playing',data.playing);
  runClock();
  for(const key of ['toggle','bigPlay']){
    const b=byId(key);b.disabled=false;glyph(b,data.wanted);
    b.setAttribute('aria-label',data.wanted?tr('Pauza'):tr('Odtwarzaj'));
  }
  renderNativeClock();
};
byId('islandArt').addEventListener('load',()=>{
  if(nativeToken)nativeCommand('art',{token:nativeToken,index,image:byId('islandArt').currentSrc});
});
// Tick only while a visible track is moving.
let clockTimer=0;
function runClock(){
  const moving=nativeToken && nativeState.playing && !document.hidden;
  if(moving && !clockTimer)clockTimer=setInterval(()=>nativeToken && nativeState.playing?renderNativeClock():runClock(),500);
  if(!moving && clockTimer){clearInterval(clockTimer);clockTimer=0;}
}
document.addEventListener('visibilitychange',()=>{refreshStats();runClock();if(document.hidden){stopDiscovery();if(copyTimer)copyLibrary(true);}else {nativeCommand('snapshot');scheduleFeed();scheduleInfo();}});
window.addEventListener('online',()=>{failedProfile='';retryAfter.clear();scheduleFeed();scheduleInfo();});
audio.addEventListener('loadedmetadata',()=>{if(!nativeToken && audio.currentSrc)playbackDuration(queue[index],audio.duration*1000);});
for(const input of document.querySelectorAll('[data-look]'))input.oninput=()=>
  changeLook({[input.dataset.look]:Number(input.value),...(input.dataset.look==='tint'?{auto:false}:{})});
byId('lookAuto').onclick=()=>changeLook({auto:!look.auto});
byId('lookMono').onclick=()=>changeLook({mono:!look.mono});
byId('lookReset').onclick=()=>changeLook(lookDefaults);
look=cleanLook(readStored('look'));applyLook();
// Every text is made anew by loading the page again. The music plays on in the service.
function reloadPage(){
  clearTimeout(lookTimer);keep('look',look);copyLibrary(true);
  if(window.LunoraMedia)nativeCommand('reload');else location.reload();
}
for(const button of document.querySelectorAll('[data-language]')){
  button.setAttribute('aria-pressed',String(button.dataset.language===language));
  button.onclick=()=>{
    if(button.dataset.language===language)return;
    if(importing){byId('status').textContent=tr('Najpierw zakończ albo zatrzymaj import.');return;}
    language=button.dataset.language;keep('language',language);sessionStorage.openSettings='1';reloadPage();
  };
}
nativeCommand('restore');
showPage(sessionStorage.openSettings?'settingsPage':'searchPage');sessionStorage.removeItem('openSettings');load('');restoreLibrary();

function trackKey(song) {
  return song.soundcloud || song.video || song.fileKey || song.documentUri || song.src || '';
}
function durationMs(value) {
  const ms = Number(value);
  return Number.isFinite(ms) && ms > 0 ? Math.round(ms) : 0;
}
function durationText(ms) {
  if (!durationMs(ms)) return '—';
  const seconds = Math.floor(ms / 1000), minutes = Math.floor(seconds / 60);
  const two = n => String(n).padStart(2, '0');
  return (minutes >= 60 ? Math.floor(minutes / 60) + ':' + two(minutes % 60) : minutes) + ':' + two(seconds % 60);
}
const rowSongs = new WeakMap(), visibleTimes = new Set(), durationCache = new Map(), retryAfter = new Map();
let infoTimer, readingInfo = false;
function remember(map, key, value) {
  map.delete(key); map.set(key, value);
  if (map.size > 400) map.delete(map.keys().next().value);
}
const durationObserver = new IntersectionObserver(entries => {
  for (const entry of entries) {
    if (entry.isIntersecting) visibleTimes.add(entry.target);
    else visibleTimes.delete(entry.target);
  }
  scheduleInfo();
}, {rootMargin:'64px 0px'});
function paintDuration(node, ms) {
  node.textContent = durationText(ms);
  node.setAttribute('aria-label', ms ? tr('Czas trwania ') + node.textContent : tr('Czas trwania niedostępny'));
  if (ms) {
    node.dateTime = 'PT' + Math.floor(ms / 1000) + 'S';
    durationObserver.unobserve(node); visibleTimes.delete(node);
  }
}
function attachDuration(node, song) {
  rowSongs.set(node, song);
  const ms = durationMs(song.durationMs) || durationCache.get(trackKey(song));
  if (ms) song.durationMs = ms;
  paintDuration(node, ms);
  if (!ms && (song.soundcloud || song.video || song.documentUri || song.fileKey)) durationObserver.observe(node);
}
function forgetTimes(container) {
  for (const node of container.querySelectorAll('time')) {
    durationObserver.unobserve(node); visibleTimes.delete(node);
  }
}
function rememberDurations(items) {
  const values = new Map();
  for (const song of items) {
    const key = trackKey(song), ms = durationMs(song.durationMs);
    if (key && ms) { values.set(key, ms); remember(durationCache, key, ms); }
  }
  if (!values.size) return;
  let changed = false;
  for (const list of playlists) for (const song of list.tracks) {
    const ms = values.get(trackKey(song));
    if (ms && song.durationMs !== ms) { song.durationMs = ms; changed = true; }
  }
  if (changed) { try { persist(false); } catch {} }
  for (const node of document.querySelectorAll('time.trackDuration')) {
    const song = rowSongs.get(node), ms = song && values.get(trackKey(song));
    if (ms) { song.durationMs = ms; paintDuration(node, ms); }
  }
}
function playbackDuration(song, value) {
  const ms = durationMs(value);
  if (!song || !ms || (song.durationMs && Math.abs(song.durationMs - ms) < 1000)) return;
  rememberDurations([{...song, durationMs:ms}]);
  song.durationMs = ms;
}
async function blobDuration(song) {
  const file = song.file || await fileStore('get', song.fileKey);
  if (!(file instanceof Blob)) return 0;
  return new Promise(resolve => {
    const probe = new Audio(), url = URL.createObjectURL(file);
    const finish = ms => {
      clearTimeout(timer); probe.onloadedmetadata = probe.onerror = null;
      probe.removeAttribute('src'); probe.load(); URL.revokeObjectURL(url); resolve(ms);
    };
    const timer = setTimeout(() => finish(0), 5000);
    probe.preload = 'metadata'; probe.onloadedmetadata = () => finish(durationMs(probe.duration * 1000));
    probe.onerror = () => finish(0); probe.src = url;
  });
}
function scheduleInfo() {
  if (readingInfo || document.hidden) return;
  clearTimeout(infoTimer); infoTimer = setTimeout(readVisibleInfo, 140);
}
async function readVisibleInfo() {
  if (document.hidden || readingInfo) return;
  const batch = new Map(), now = Date.now();
  for (const node of visibleTimes) {
    const song = rowSongs.get(node), key = trackKey(song);
    if (node.isConnected && node.getClientRects().length && !song.durationMs && (retryAfter.get(key) || 0) <= now)
      batch.set(key, song);
    if (batch.size === 16) break;
  }
  if (!batch.size) return;
  readingInfo = true;
  const pending = [...batch.values()], remote = pending.filter(s => /^sc:[0-9]{1,16}$/.test(s.soundcloud));
  // Batch SoundCloud IDs. File metadata and legacy lookups are handled one at a time.
  const work = remote.length ? remote : pending.slice(0, 1);
  try {
    let found = [];
    if (remote.length) {
      const ids = remote.map(s => s.soundcloud.slice(3)).join(',');
      found = await (await fetch('/track-info?ids=' + ids)).json();
    } else {
      const song = work[0];
      let ms = 0;
      if (song.documentUri) ms = (await (await fetch('/local-info?uri=' + encodeURIComponent(song.documentUri))).json()).durationMs;
      if (!durationMs(ms) && song.fileKey) ms = await blobDuration(song);
      if (song.video) ms = (await (await fetch('/legacy-duration?id=' + encodeURIComponent(song.video))).json()).durationMs;
      found = [{...song, durationMs:ms}];
    }
    if (Array.isArray(found)) rememberDurations(found);
  } catch {} finally {
    for (const song of work) if (!durationCache.has(trackKey(song))) remember(retryAfter, trackKey(song), Date.now() + 600000);
    readingInfo = false; scheduleInfo();
  }
}

function normalized(text) { return tokens(text).join(' '); }
function titleOf(song) { return String(song.name || '').replace(/\.(mp3|m4a|aac|ogg|opus|flac|wav)$/i,'').trim(); }
function artistOf(song) {
  const artist = (song.artist || '').trim();
  return /^(soundcloud|z telefonu|from phone|youtube|unknown)$/i.test(artist) ? '' : artist;
}
function catalogMatch(seed, hits) {
  let name=titleOf(seed), artist=artistOf(seed);
  if (!artist) {
    const parts=name.match(/^(.+?)\s+[-–—]\s+(.+)$/);
    if (parts) {artist=parts[1];name=parts[2];}
  }
  if (artist) return matchTrack({name,artist},hits);
  const duration=durationMs(seed.durationMs);
  if (!duration) return null;
  const exact=hits.filter(s=>normalized(titleOf(s))===normalized(name) && durationMs(s.durationMs)
    && Math.abs(s.durationMs-duration)<Math.min(3000,duration*.035));
  return exact.length===1 ? exact[0] : null;
}
function recording(song) { return normalized(artistOf(song)) + '|' + normalized(titleOf(song)); }
function libraryProfile() {
  const tracks = new Map(), recordings = new Set(), untitledArtists = new Set();
  for (const list of playlists) for (const song of list.tracks) {
    const key = trackKey(song) || recording(song);
    if (!titleOf(song)) continue;
    tracks.set(key, song); recordings.add(recording(song));
    if (!artistOf(song)) untitledArtists.add(normalized(titleOf(song)));
  }
  const keys = [...tracks].map(([key,song]) => key+'|'+recording(song)).sort();
  let hash = 2166136261;
  for (const key of keys) for (const ch of key + '\n') hash = Math.imul(hash ^ ch.charCodeAt(0), 16777619);
  return {tracks, recordings, untitledArtists, id:keys.length + '-' + (hash >>> 0)};
}
function discoverSeeds(profile, turn) {
  const groups = new Map();
  for (const song of profile.tracks.values()) {
    const knownStyle = style(styleQuery(song));
    const key = knownStyle ? 'style:'+knownStyle : 'artist:'+(normalized(artistOf(song)) || trackKey(song) || recording(song));
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(song);
  }
  const ranked = [...groups.values()].sort((a,b) => b.length-a.length);
  if (!ranked.length) return [];
  // Represent frequently saved styles and rotate through other parts of the library.
  const topCount = ranked.filter(group=>group.length===ranked[0].length).length;
  const first = ranked.splice(turn % topCount, 1)[0], chosen = [first];
  for (let i=0; i<Math.min(2,ranked.length); i++) chosen.push(ranked[(turn+i)%ranked.length]);
  const songs = [];
  for (let offset=0; songs.length<3 && offset<Math.max(...chosen.map(g=>g.length)); offset++)
    for (const group of chosen) if (songs.length<3 && offset<group.length) songs.push(group[(turn+offset)%group.length]);
  return songs;
}
function enrichSeeds(seeds, metadata) {
  const byKey = new Map(metadata.map(song=>[trackKey(song),song]));
  let changed = false;
  for (const seed of seeds) {
    const result = byKey.get(trackKey(seed));
    if (!result) continue;
    for (const field of ['genre','tags','bpm','waveform','catalogId']) {
      if (result[field] != null && JSON.stringify(result[field]) !== JSON.stringify(seed[field])) {
        seed[field] = result[field]; changed = true;
      }
    }
    seed.styleChecked = Date.now(); changed = true;
  }
  if (changed) try {persist(false);} catch {}
}
const feedStore = 'lunora-discovery-v2', feedLifetime = 24 * 60 * 60 * 1000;
let feedCache;
try { feedCache = JSON.parse(localStorage.getItem(feedStore) || 'null'); } catch {}
let feedHome = true, feedTimer, feedRun, feedPaint = '', failedProfile = '', retryFeedAt = 0;
function feedVisible() { return feedHome && !document.hidden && !byId('searchPage').hidden; }
function scheduleFeed() {
  clearTimeout(feedTimer);
  if (feedVisible() && !importing) feedTimer = setTimeout(() => refreshFeed(false), 200);
}
function stopDiscovery() {
  clearTimeout(feedTimer);
  if (feedRun) { feedRun.abort(); feedRun = null; }
  byId('refreshFeed').disabled = false;
  byId('feedRows').removeAttribute('aria-busy');
}
function displayFeed(rows, note, key) {
  byId('feedNote').textContent = feedNoteText(note);
  if (feedPaint === key) return;
  feedPaint = key;
  const target = byId('feedRows');
  clearCovers(target); renderSongs(rows, null, target);
}
async function refreshFeed(manual) {
  if (!feedVisible()) return;
  const profile = libraryProfile(), button = byId('refreshFeed');
  button.hidden = !profile.tracks.size;
  if (!profile.tracks.size) {
    stopDiscovery(); displayFeed([], tr('Dodaj utwór do playlisty, a znajdziesz tu podobne nagrania.'), 'empty');
    if (feedCache) { feedCache = null; try { localStorage.removeItem(feedStore); } catch {} }
    return;
  }
  const same = feedCache?.profile === profile.id;
  const cached = same && Array.isArray(feedCache.rows) ? feedCache.rows : [];
  if (cached.length && !manual) displayFeed(cached, feedCache.note, 'saved-'+profile.id+'-'+feedCache.at);
  if (!manual && same && cached.length && Date.now()-feedCache.at < feedLifetime) return;
  if (!manual && failedProfile===profile.id && Date.now()<retryFeedAt) return;
  if (feedRun?.profile === profile.id && !manual) return;
  stopDiscovery();
  const run = new AbortController(); run.profile = profile.id; feedRun = run;
  const turn = manual && same ? feedCache.turn + 1 : Math.floor(Date.now()/86400000);
  const seeds = discoverSeeds(profile, turn), remote = seeds.filter(s=>/^sc:[0-9]{1,16}$/.test(s.soundcloud));
  const read = async url => {
    const data = await (await fetch(url, {signal:run.signal})).json();
    if (!Array.isArray(data)) throw Error('catalog');
    return data;
  };
  button.disabled = true; byId('feedRows').setAttribute('aria-busy','true');
  if (!cached.length) displayFeed([], tr('Dobieram utwory z Twoich playlist…'), 'loading-'+profile.id);
  try {
    const fetchCatalog = async url => {
      try { return await read(url); }
      catch (e) { if(run.signal.aborted)throw e; return []; }
    };
    const stale = remote.filter(s=>!s.styleChecked || Date.now()-s.styleChecked>30*86400000);
    const catalog=remote.length ? await fetchCatalog('/related?ids='+remote.map(s=>s.soundcloud.slice(3)).join(',')
      +(stale.length?'&profile=1':'')) : [];
    if (feedRun!==run || !feedVisible()) return;
    const related=catalog.filter(s=>s.seed);
    enrichSeeds(stale,catalog.filter(s=>!s.seed));
    const searches=new Map();
    function search(query) {
      const q=String(query||'').trim().slice(0,200);
      if (!q) return Promise.resolve([]);
      if (!searches.has(q)) searches.set(q,fetchCatalog('/catalog?q='+encodeURIComponent(q)));
      return searches.get(q);
    }
    // For a local or legacy track, only borrow descriptors from an identifiable recording.
    const resolvedSeeds=await Promise.all(seeds.map(async seed=>{
      if (seed.soundcloud || seed.catalogId || styleQuery(seed)) return seed;
      const matches=await search([artistOf(seed),titleOf(seed)].filter(Boolean).join(' '));
      const exact=catalogMatch(seed,matches);
      if (!exact) return seed;
      profile.recordings.add(recording(exact));
      enrichSeeds([seed],[{...seed,catalogId:exact.soundcloud,genre:exact.genre,tags:exact.tags,bpm:exact.bpm,waveform:exact.waveform}]);
      return seed;
    }));
    if (run.signal.aborted) return;
    const localIds=resolvedSeeds.map(s=>s.catalogId).filter(id=>/^sc:[0-9]{1,16}$/.test(id));
    const localRelated=localIds.length ? await fetchCatalog('/related?ids='+localIds.map(id=>id.slice(3)).join(',')) : [];
    const available=related.concat(localRelated);
    const styleSeed = resolvedSeeds.find(s=>styleQuery(s));
    const groups=await Promise.all(resolvedSeeds.map(async seed=>{
      const group=available.filter(s=>s.seed && s.seed===(seed.soundcloud||seed.catalogId));
      if (group.some(s=>!profile.tracks.has(s.soundcloud))) return group;
      return search(styleQuery(seed)||artistOf(seed)||titleOf(seed));
    }));
    // One cross-artist style search supplements the provider's related lists.
    if (styleSeed) groups.push(await search(styleQuery(styleSeed)));
    if (feedRun!==run || !feedVisible()) return;
    const shortlist=rankedFeed(groups,resolvedSeeds,profile,turn);
    if (resolvedSeeds.some(s=>s.waveform))
      await loadShapes([...resolvedSeeds,...shortlist.slice(0,8)],read,run.signal);
    if (feedRun!==run || !feedVisible() || libraryProfile().id!==profile.id) return;
    const rows = rankedFeed(groups,resolvedSeeds,profile,turn);
    if (!rows.length) throw Error('empty');
    const styles=[...new Set(resolvedSeeds.map(s=>styleQuery(s)).filter(Boolean))];
    const note = styles.length ? 'W klimacie: '+styles.slice(0,3).join(' · ')
      : 'Podobne do '+seeds.map(s=>'„'+titleOf(s)+'”').join(' · ');
    feedCache = {profile:profile.id, turn, at:Date.now(), rows, note};
    try { localStorage.setItem(feedStore,JSON.stringify(feedCache)); } catch {}
    failedProfile = ''; displayFeed(rows, note, 'saved-'+profile.id+'-'+feedCache.at);
  } catch {
    if (run.signal.aborted || feedRun!==run) return;
    failedProfile = profile.id; retryFeedAt = Date.now()+60000;
    displayFeed(cached, cached.length ? tr('Ostatnie polecenia. Odśwież, aby spróbować ponownie.') : tr('Brak nowych propozycji. Spróbuj odświeżyć później.'), 'retry-'+profile.id+'-'+(feedCache?.at||0));
  } finally {
    if (feedRun===run) { feedRun=null; button.disabled=false; byId('feedRows').removeAttribute('aria-busy'); }
  }
}

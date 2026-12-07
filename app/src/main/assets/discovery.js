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
  node.setAttribute('aria-label', ms ? 'Czas trwania ' + node.textContent : 'Czas trwania niedostępny');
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
  return /^(soundcloud|z telefonu|youtube|unknown)$/i.test(artist) ? '' : artist;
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
    const key = normalized(artistOf(song)) || trackKey(song) || recording(song);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(song);
  }
  const ranked = [...groups.values()].sort((a,b) => b.length-a.length);
  if (!ranked.length) return [];
  // Give frequently saved artists a place, then rotate the other seeds across the library.
  const topCount = ranked.filter(group=>group.length===ranked[0].length).length;
  const first = ranked.splice(turn % topCount, 1)[0], chosen = [first];
  for (let i=0; i<Math.min(2,ranked.length); i++) chosen.push(ranked[(turn+i)%ranked.length]);
  const songs = [];
  for (let offset=0; songs.length<3 && offset<Math.max(...chosen.map(g=>g.length)); offset++)
    for (const group of chosen) if (songs.length<3 && offset<group.length) songs.push(group[(turn+offset)%group.length]);
  return songs;
}
function mixFeed(groups, profile, turn) {
  const used = new Set(profile.tracks.keys()), titles = new Set(profile.recordings), rows = [];
  const buckets = groups.map(group => {
    if (!group.length) return [];
    const start = turn % group.length;
    return group.slice(start).concat(group.slice(0,start));
  });
  const longest = Math.max(0, ...buckets.map(g=>g.length));
  for (let i=0; i<longest && rows.length<12; i++) for (const bucket of buckets) {
    const song = bucket[i];
    if (!song?.soundcloud || !song.name || used.has(song.soundcloud) || titles.has(recording(song))
        || profile.untitledArtists.has(normalized(titleOf(song)))) continue;
    used.add(song.soundcloud); titles.add(recording(song)); rows.push(song);
    if (rows.length === 12) break;
  }
  return rows;
}
const feedStore = 'lunora-discovery-v1', feedLifetime = 24 * 60 * 60 * 1000;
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
  byId('feedNote').textContent = note;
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
    stopDiscovery(); displayFeed([], 'Dodaj utwór do playlisty, a znajdziesz tu podobne nagrania.', 'empty');
    if (feedCache) { feedCache = null; try { localStorage.removeItem(feedStore); } catch {} }
    return;
  }
  const same = feedCache?.profile === profile.id;
  const cached = same && Array.isArray(feedCache.rows) ? mixFeed([feedCache.rows], profile, 0) : [];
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
  if (!cached.length) displayFeed([], 'Dobieram utwory z Twoich playlist…', 'loading-'+profile.id);
  try {
    let related = [];
    if (remote.length) {
      try { related = await read('/related?ids='+remote.map(s=>s.soundcloud.slice(3)).join(',')); } catch (e) { if(run.signal.aborted)throw e; }
    }
    const groups = [], searches = new Map();
    for (const seed of seeds) {
      if (run.signal.aborted) return;
      let group = related.filter(s=>s.seed === seed.soundcloud && !!s.seed);
      if (!mixFeed([group],profile,0).length) {
        const query = (artistOf(seed)||titleOf(seed)).slice(0,200);
        try {
          if (!searches.has(query)) searches.set(query, read('/catalog?q='+encodeURIComponent(query)));
          group = await searches.get(query);
        }
        catch(e) { if(run.signal.aborted)throw e; }
      }
      groups.push(group);
    }
    if (feedRun!==run || !feedVisible() || libraryProfile().id!==profile.id) return;
    const rows = mixFeed(groups,profile,turn);
    if (!rows.length) throw Error('empty');
    const note = 'Podobne do '+seeds.filter((_,i)=>groups[i].length).map(s=>'„'+titleOf(s)+'”').join(' · ');
    feedCache = {profile:profile.id, turn, at:Date.now(), rows, note};
    try { localStorage.setItem(feedStore,JSON.stringify(feedCache)); } catch {}
    failedProfile = ''; displayFeed(rows, note, 'saved-'+profile.id+'-'+feedCache.at);
  } catch {
    if (run.signal.aborted || feedRun!==run) return;
    failedProfile = profile.id; retryFeedAt = Date.now()+60000;
    displayFeed(cached, cached.length ? 'Ostatnie polecenia. Odśwież, aby spróbować ponownie.' : 'Brak nowych propozycji. Spróbuj odświeżyć później.', 'retry-'+profile.id+'-'+(feedCache?.at||0));
  } finally {
    if (feedRun===run) { feedRun=null; button.disabled=false; byId('feedRows').removeAttribute('aria-busy'); }
  }
}

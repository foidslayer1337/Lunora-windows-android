// Common alternate spellings describe the same style in uploader-supplied metadata.
const styleAliases = new Map([
  ['hip hop','hiphop'], ['hip hop rap','hiphop'], ['hiphop rap','hiphop'], ['rap hip hop','hiphop'],
  ['drum and bass','dnb'], ['drum n bass','dnb'], ['drum bass','dnb'], ['d n b','dnb'],
  ['r b','rnb'], ['rnb soul','rnb'], ['rhythm and blues','rnb'], ['lo fi','lofi'],
  ['rock alternatywny','alternative rock']
]);
const styleParents = {trap:'hiphop',drill:'hiphop','boom bap':'hiphop','gangsta rap':'hiphop',rap:'hiphop',
      'deep house':'house','tech house':'house','progressive house':'house','liquid dnb':'dnb',
      'alternative rock':'rock','indie rock':'rock','pop punk':'punk','black metal':'metal','death metal':'metal'};
const genericStyles = new Set(['music','soundcloud','new','official','original','original mix','audio','track','single','remix','free download','all music genres','various']);
function style(value) {
  const clean = normalized(String(value || ''));
  return genericStyles.has(clean) ? '' : (styleAliases.get(clean) || clean);
}
function palette(song) {
  const weights = new Map();
  function add(raw, weight) {
    const name = style(raw);
    if (!name) return;
    weights.set(name, Math.max(weights.get(name) || 0, weight));
    // Preserve the full subgenre and give its parent a smaller vote.
    const parent = Object.prototype.hasOwnProperty.call(styleParents,name) && styleParents[name];
    if (parent) weights.set(parent, Math.max(weights.get(parent) || 0, weight * .6));
  }
  add(song.genre, 1);
  for (const tag of (Array.isArray(song.tags) ? song.tags.slice(0,18) : [])) add(tag, .65);
  return weights;
}
function tempoSimilarity(a, b) {
  if (!(a >= 35 && b >= 35)) return 0;
  let gap = Infinity;
  for (const ratio of [.5, 1, 2]) gap = Math.min(gap, Math.abs(Math.log2(a * ratio / b)));
  return Math.max(0, 1-gap/.21);
}
function sonicSimilarity(a, b) {
  if (!Array.isArray(a) || !Array.isArray(b) || a.length!==3 || b.length!==3) return 0;
  const delta = Math.abs(a[0]-b[0]) + Math.abs(a[1]-b[1])*.8 + Math.abs(a[2]-b[2])*1.2;
  return Math.max(0, 1 - delta / .7);
}
function matchStyles(a, b) {
  let shared = 0, strongest = 0;
  for (const [tag, weight] of a) {
    const overlap = Math.min(weight,b.get(tag) || 0);
    shared += overlap;
    strongest = Math.max(strongest,overlap);
  }
  return .72*strongest + .28*Math.min(1,shared/1.65);
}
function styleQuery(song) {
  return [song.genre, ...(Array.isArray(song.tags) ? song.tags : [])].find(t=>style(t)) || '';
}
function rankedFeed(groups, seeds, profile, turn) {
  const profileTags = new Map(), seedsWithTags = seeds.map(s=>({song:s,tags:palette(s)}));
  for (const saved of profile.tracks.values()) {
    for (const [tag, weight] of palette(saved)) profileTags.set(tag,(profileTags.get(tag)||0)+weight);
  }
  let topWeight = 1;
  for (const weight of profileTags.values()) topWeight = Math.max(topWeight,weight);
  const knownIds = new Set([...profile.tracks.values()].map(s=>s.catalogId).filter(Boolean));
  const candidates = new Map();
  groups.forEach((group,i)=>group.forEach((song,position)=>{
    if (!song?.soundcloud || !song.name || profile.tracks.has(song.soundcloud) || knownIds.has(song.soundcloud) || profile.recordings.has(recording(song))
        || profile.untitledArtists.has(normalized(titleOf(song)))) return;
    const tags=palette(song), matches=seedsWithTags.map(({song:seed,tags:seedTags},index)=>{
      const related = index===i && song.seed && song.seed===(seed.soundcloud || seed.catalogId);
      return matchStyles(seedTags,tags)*5.5 + tempoSimilarity(seed.bpm,song.bpm)*1.3
        + sonicSimilarity(seed.shape,song.shape)*1.7 + (related ? 1.65 : 0)
        + (artistOf(seed) && normalized(artistOf(seed))===normalized(artistOf(song)) ? .28 : 0);
    });
    let taste = 0;
    for (const [tag,weight] of tags) taste = Math.max(taste,weight*(profileTags.get(tag)||0)/topWeight);
    const score=Math.max(0,...matches)+taste*.9 + .35/(1+position*.13);
    const previous=candidates.get(song.soundcloud);
    if (!previous || score>previous.score) candidates.set(song.soundcloud,{song,score});
  }));
  function tie(song) {
    let h=turn|0;
    for (const char of song.soundcloud) h=Math.imul(h^char.charCodeAt(0),16777619);
    return (h>>>0)/4294967296*.09;
  }
  const pool=[...candidates.values()], rows=[], artists=new Map(), titles=new Set();
  while (pool.length && rows.length<12) {
    let best=-1, high=-Infinity;
    for (let i=0;i<pool.length;i++) {
      const {song,score}=pool[i];
      if (titles.has(recording(song))) continue;
      const n=artists.get(normalized(artistOf(song)))||0;
      const adjusted=score+tie(song)-n*1.35;
      if (adjusted>high) { high=adjusted;best=i; }
    }
    if (best<0) break;
    const {song}=pool.splice(best,1)[0], artist=normalized(artistOf(song));
    rows.push(song); titles.add(recording(song));
    if (artist) artists.set(artist,(artists.get(artist)||0)+1);
  }
  return rows;
}

const waveStore='lunora-wave-v1';
let waveCache=new Map();
try { waveCache=new Map(JSON.parse(localStorage.getItem(waveStore)||'[]')); } catch {}
async function loadShapes(songs,read,signal) {
  const unique=[...new Set(songs.map(s=>s.waveform).filter(Boolean))], pending=[];
  for (const url of unique) {
    const hit=waveCache.get(url);
    if (!hit || hit.until<Date.now()) pending.push(url);
  }
  async function worker() {
    while (pending.length && !signal.aborted) {
      const url=pending.shift();
      try {
        const a=await read('/waveform?url='+encodeURIComponent(url));
        if (signal.aborted) return;
        const shape=a.length===3 && a.every(x=>Number.isFinite(x) && x>=0 && x<=1) ? a : null;
        remember(waveCache,url,{shape,until:Date.now()+(shape?30*86400000:3600000)});
      } catch { if(signal.aborted)return; }
    }
  }
  await Promise.all([worker(),worker(),worker()]);
  for (const s of songs) {
    const shape=waveCache.get(s.waveform)?.shape;
    if (shape) s.shape=shape;
  }
  if (!signal.aborted && unique.length) try {localStorage.setItem(waveStore,JSON.stringify([...waveCache]));} catch {}
}

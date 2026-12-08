const {readFileSync}=require('node:fs');
const {join}=require('node:path');
const vm=require('node:vm');
const assert=require('node:assert/strict');
const root=join(__dirname,'../../app/src/main/assets');
const ctx={assert,localStorage:{getItem:()=>null},IntersectionObserver:class{}, console};
vm.createContext(ctx);
for (const name of ['affinity.js','discovery.js']) vm.runInContext(readFileSync(join(root,name),'utf8'),ctx);
vm.runInContext(`
  function tokens(t){return String(t||'').toLowerCase().match(/[a-z0-9]+/g)||[];}
  const seed={name:'Seed',artist:'Original',soundcloud:'sc:1',genre:'Hip-Hop',tags:['dark','synth'],bpm:80,shape:[.7,.1,.2]};
  const rows=[
    {name:'Artist only',artist:'Original',genre:'country',soundcloud:'sc:2',seed:'sc:1',bpm:115,shape:[.99,0,.01]},
    {...seed,name:'New artist',artist:'Other',genre:'hip hop',bpm:160,soundcloud:'sc:3'},
    {...seed,name:'Different dynamics',artist:'Another',genre:'hip hop',bpm:160,shape:[.95,0,.02],soundcloud:'sc:4'},
    seed
  ];
  const playlists=[{tracks:[seed]}],p=libraryProfile();
  const picks=rankedFeed([rows,rows], [seed],p,0);
  assert.deepEqual(picks.map(s=>s.name),['New artist','Different dynamics','Artist only']);
  assert.equal(tempoSimilarity(80,160),1);
  assert.equal(style('Drum & Bass'),style('DnB'));
  assert.ok(matchStyles(palette({genre:'trap'}),palette({genre:'hip hop'}))>0);
  assert.equal(style('free download'),'');
  assert.equal(styleQuery({tags:['music','dream pop']}),'dream pop');
`,ctx);
console.log('PASS genre, tag, tempo, waveform ranking, artist novelty, duplicates, library exclusion');

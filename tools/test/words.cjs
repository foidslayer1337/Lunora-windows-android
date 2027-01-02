// Every Polish text of the Android page needs an English one in words.js.
const {readFileSync}=require('node:fs');
const {join}=require('node:path');
const vm=require('node:vm');
const assert=require('node:assert/strict');
const read=name=>readFileSync(join(__dirname,'../../app/src/main/assets',name),'utf8');
const english=vm.runInNewContext(read('words.js').match(/const english = (\{[\s\S]*?\n\});/)[1].replace(/^/,'(')+')');
const used=new Set(), missing=[];
function need(text,where){used.add(text);if(!Object.hasOwn(english,text))missing.push(where+': '+text);}

const html=read('index.html').replace(/<script[\s\S]*?<\/script>|<title>.*?<\/title>/g,'').replace(/<(\w+)[^>]* lang="[^"]*"[^>]*>[^<]*<\/\1>/g,'');
const same=new Set(['Lunora','min','+12 dB','−12 dB','0 dB']);
for(const [,text] of html.matchAll(/>([^<]+)</g)){const t=text.trim();if(/\p{L}/u.test(t)&&!same.has(t))need(t,'index.html');}
for(const [,text] of html.matchAll(/(?:aria-label|placeholder)="([^"]+)"/g))need(text,'index.html');

// Names kept in the library stay Polish there and are translated when they are shown.
const stored=new Set(['Ręcznie','Płasko']);
const identifiers=['Płasko','Bas','Wokal','W klimacie: ','Podobne do '];
identifiers.forEach(t=>need(t,'stored names'));
for(const name of ['app.js','discovery.js','look.js','lens.js','affinity.js']){
  const code=read(name);
  for(const [,text] of code.matchAll(/\btr\('((?:[^'\\]|\\.)*)'\)/g))need(text,name);
  const rest=code.replace(/\btr\('(?:[^'\\]|\\.)*'\)/g,'').replace(/^\s*\/\/.*$/gm,'');
  for(const [,text] of rest.matchAll(/'([^'\n]*[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ][^'\n]*)'/g))if(!stored.has(text))missing.push(name+' without tr: '+text);
}
assert.deepEqual(missing,[]);
assert.deepEqual(Object.keys(english).filter(t=>!used.has(t)),[],'not used');
console.log('PASS '+used.size+' texts in English');

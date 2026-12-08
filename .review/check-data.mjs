import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
const mode=process.argv[2], pkg=process.argv[3];
const adb=(...args)=>execFileSync('adb',args,{encoding:'utf8'}).trim();
const delay=ms=>new Promise(r=>setTimeout(r,ms));
adb('shell','am','start','-W','-n',pkg+'/pl.bigp.player.MainActivity');
let page;
for(let i=0;i<60&&!page;i++){
  try {
    const pid=adb('shell','pidof',pkg).split(/\s+/)[0];
    if(pid){
      adb('forward','tcp:9222','localabstract:webview_devtools_remote_'+pid);
      const pages=await (await fetch('http://127.0.0.1:9222/json/list')).json();
      page=pages.find(p=>p.url?.includes('appassets.androidplatform.net/assets/index.html'));
    }
  }catch{}
  if(!page)await delay(500);
}
assert.ok(page,'Expected a running debug WebView');
const socket=new WebSocket(page.webSocketDebuggerUrl);
await new Promise((ok,fail)=>{socket.onopen=ok;socket.onerror=fail;});
const messages=new Map();let seq=0;
socket.onmessage=e=>{const data=JSON.parse(e.data);if(messages.has(data.id))messages.get(data.id).ok(data);};
socket.onclose=()=>{for(const pending of messages.values())pending.fail(new Error('WebView closed'));};
async function evaluate(expression){
  const id=++seq;
  let timer;
  try {
    const promise=new Promise((ok,fail)=>{
      messages.set(id,{ok,fail});
      timer=setTimeout(()=>fail(new Error('WebView timeout for '+expression)),15000);
      socket.send(JSON.stringify({id,method:'Runtime.evaluate',params:{expression,awaitPromise:true,returnByValue:true}}));
    });
    const result=await promise;
    assert.ok(!result.result?.exceptionDetails&&result.result?.result,JSON.stringify(result));
    return result.result.result.value;
  } finally {clearTimeout(timer);messages.delete(id);}
}
for(let i=0;i<60;i++){if(await evaluate("typeof fileStore==='function'"))break;await delay(250);}
await evaluate("showPage('libraryPage')");
if(mode==='seed'){
  await evaluate("if(!playlists.some(p=>p.name==='Cardio fixture'))playlists.push({name:'Cardio fixture',tracks:[{name:'Mezzo',soundcloud:'sc:583011102'}]});persist();fileStore('put','fixture-file',new Blob(['audio-fixture']))");
}
assert.equal(await evaluate("JSON.parse(localStorage.getItem('playlists')).filter(p=>p.name==='Cardio fixture'&&p.tracks[0].soundcloud==='sc:583011102').length"),1);
assert.equal(await evaluate("fileStore('get','fixture-file').then(b=>b.text())"),'audio-fixture');
console.log(mode+' verified both playlist and IndexedDB file in '+pkg);
socket.close();


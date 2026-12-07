from http.server import ThreadingHTTPServer,SimpleHTTPRequestHandler
from threading import Thread
from pathlib import Path
from functools import partial
from playwright.sync_api import sync_playwright
import json
root=Path.cwd()
class Quiet(SimpleHTTPRequestHandler):
    def log_message(self,*a): pass
server=ThreadingHTTPServer(('127.0.0.1',0),partial(Quiet,directory=str(root/'app/src/main')))
Thread(target=server.serve_forever,daemon=True).start()
site=f'http://127.0.0.1:{server.server_port}'
def song(i,title=None,ms=None,seed=None):
 d=dict(soundcloud='sc:'+str(i),artist='Artysta '+str(i),name=title or 'Tytuł '+str(i),image='mark.svg')
 if ms:d['durationMs']=ms
 if seed:d['seed']='sc:'+str(seed)
 return d
with sync_playwright() as pw:
 br=pw.chromium.launch(executable_path='/usr/bin/google-chrome',args=['--no-sandbox'])
 for width in [360,412]:
  ctx=br.new_context(viewport={'width':width,'height':800},is_mobile=True,has_touch=True)
  page=ctx.new_page(); errors=[]; requests=[]
  page.on('pageerror',lambda e: errors.append(str(e)))
  one=song(11,'Forever Young');two=song(22,'ICE CREAM',74000)
  old=[song(i,'Starszy utwór '+str(i)) for i in range(99,160)]
  lists=[{'name':'Cardio','tracks':[one,two]},{'name':'Starsza','tracks':old}]
  page.add_init_script('if(!localStorage.playlists)localStorage.playlists='+json.dumps(json.dumps(lists))+';window.LunoraMedia={postMessage:s=>(window.mediaCommands??=[]).push(JSON.parse(s))};')
  def route(req):
   from urllib.parse import urlparse,parse_qs
   path=urlparse(req.request.url);q=parse_qs(path.query);requests.append(path.path)
   if path.path=='/related':
    ids=q['ids'][0].split(','); candidates=[song(11,'Forever Young',155000,ids[0])]
    for k,i in enumerate(ids):
      for n in range(5):candidates.append(song(700+10*k+n,'Nowa piosenka '+str(k+1)+' · '+str(n+1),3661000 if n==0 else 181000,i))
    candidates.append(candidates[1]);data=candidates
   elif path.path=='/track-info': data=[song(i,ms=201000) for i in q['ids'][0].split(',')]
   elif path.path=='/catalog':data=[song(92,'Szukany tytuł',93000)]
   else:return req.continue_()
   req.fulfill(json=data)
  page.route('**/*',route)
  page.goto(site+'/assets/index.html')
  page.wait_for_selector('#feedRows .songline')
  assert page.locator('#feedRows .songline').count()==12
  assert 'Forever Young' not in page.locator('#feedRows').inner_text()
  assert page.locator('#feedRows time').first.text_content()!='—'
  assert page.evaluate('document.documentElement.scrollWidth===document.documentElement.clientWidth')
  page.screenshot(path=str(root/f'.review/feed-{width}.png'))
  first=page.locator('#feedRows .songline button').first
  first.click()
  assert page.evaluate("mediaCommands.filter(c=>c.command==='queue').at(-1).tracks.length") == 12
  page.locator('#feedRows .more').first.click(); page.get_by_role('button',name='＋ Cardio').click()
  page.wait_for_function("playlists[0].tracks.length===3")
  page.locator('[data-page=libraryPage]').click();page.locator('#libraryCards button').first.click()
  page.wait_for_function("document.querySelector('#tracks time').textContent==='3:21'")
  assert page.evaluate("JSON.parse(localStorage.playlists)[0].tracks[0].durationMs")==201000
  assert page.locator('#tracks time').nth(1).text_content()=='1:14'
  page.get_by_role('button',name='‹ Playlisty').click();page.locator('#libraryCards button').nth(1).click()
  page.wait_for_function("document.querySelector('#tracks time').textContent==='3:21'")
  assert page.locator('#tracks time').last.text_content()=='—'
  page.locator('#tracks time').last.scroll_into_view_if_needed();page.wait_for_function("[...document.querySelectorAll('#tracks time')].at(-1).textContent==='3:21'")
  page.locator('[data-page=searchPage]').click();page.locator('#query').fill('Szukany');page.locator('.searchbox button').click()
  page.wait_for_selector('#results time');assert page.locator('#results time').text_content()=='1:33'
  assert not page.locator('#discovery').is_visible()
  page.locator('#query').fill('');page.wait_for_selector('#feedRows .songline')
  page.locator('#refreshFeed').click();page.wait_for_function("!byId('refreshFeed').disabled")
  hits=requests.count('/related');page.reload();page.wait_for_selector('#feedRows .songline')
  assert hits==requests.count('/related'),requests
  assert not any(y in requests for y in ['/listen','/resolve'])
  assert not errors,errors
  print(f'PASS {width}px: 12 personal picks, native queue, save, legacy length persistence, lazy visible batches, search, refresh, cached reopening; zero media requests')
  ctx.close()
 br.close()
server.shutdown()

package pl.bigp.player;

import android.app.Instrumentation;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.webkit.WebView;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.concurrent.*;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public class PlaybackRegressionTest {
    private final Instrumentation test=InstrumentationRegistry.getInstrumentation();
    private final Context context=test.getTargetContext();
    private WebView view;
    private String js(String script) throws Exception {
        CompletableFuture<String> value=new CompletableFuture<>();
        test.runOnMainSync(()->view.evaluateJavascript(script,value::complete));
        return value.get(10,TimeUnit.SECONDS);
    }
    private void waitFor(String script) throws Exception {
        long end=SystemClock.elapsedRealtime()+30000;
        while(SystemClock.elapsedRealtime()<end){
            try{if("true".equals(js(script)))return;}
            catch(TimeoutException loading){/* A navigation may replace the document before its callback runs. */}
            SystemClock.sleep(120);
        }
        fail(script+" state="+js("JSON.stringify(nativeState)"));
    }
    private Uri tone(int seconds) throws Exception {
        int rate=16000,samples=rate*seconds;
        ByteBuffer b=ByteBuffer.allocate(44+samples*2).order(ByteOrder.LITTLE_ENDIAN);
        b.putInt(0x46464952).putInt(b.capacity()-8).putInt(0x45564157).putInt(0x20746d66)
            .putInt(16).putShort((short)1).putShort((short)1).putInt(rate).putInt(rate*2)
            .putShort((short)2).putShort((short)16).putInt(0x61746164).putInt(samples*2);
        for(int i=0;i<samples;i++)b.putShort((short)(5000*Math.sin(2*Math.PI*440*i/rate)));
        ContentValues meta=new ContentValues();
        meta.put(MediaStore.Audio.Media.DISPLAY_NAME,"lunora-playback-test.wav");
        meta.put(MediaStore.Audio.Media.MIME_TYPE,"audio/wav");
        Uri uri=context.getContentResolver().insert(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,meta);
        try(OutputStream out=context.getContentResolver().openOutputStream(uri)){out.write(b.array());}
        return uri;
    }
    private MainActivity openPlayer() throws Exception {
        MainActivity activity=(MainActivity)test.startActivitySync(new Intent(context,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        java.lang.reflect.Field field=MainActivity.class.getDeclaredField("view");
        field.setAccessible(true);view=(WebView)field.get(activity);
        return activity;
    }
    @Test public void fallsBackAndDecodesWhenNativeSourceFails() throws Exception {
        Uri uri=tone(6);
        MainActivity activity=openPlayer();
        long before=ListeningStats.get(context).snapshot().getLong("totalMs");
        try(java.io.InputStream in=context.getContentResolver().openInputStream(uri);
            java.io.ByteArrayOutputStream out=new java.io.ByteArrayOutputStream()){
            waitFor("typeof window.nativeUpdate==='function'");
            byte[] buf=new byte[8192];int count;
            while((count=in.read(buf))!=-1)out.write(buf,0,count);
            String base64=android.util.Base64.encodeToString(out.toByteArray(),android.util.Base64.NO_WRAP);
            js("const fixtureBytes=Uint8Array.from(atob("+JSONObject.quote(base64)+"),c=>c.charCodeAt(0));"
                +"const fixtureUrl=URL.createObjectURL(new Blob([fixtureBytes],{type:'audio/wav'}));"
                +"const originalFetch=window.fetch;window.fetch=(url,...args)=>String(url).startsWith('/resolve?')"
                +"?Promise.resolve({json:async()=>({ready:true,hls:fixtureUrl})}):originalFetch(url,...args);"
                +"renderSongs([{name:'Fallback',artist:'Test',image:'mark.svg',soundcloud:'invalid-fixture'}]);"
                +"document.querySelector('#results .songline button').click()");
            waitFor("webQueue && !nativeToken && !audio.paused && audio.currentTime>1.8");
            assertTrue(ListeningStats.get(context).snapshot().getLong("totalMs")>=before+1200);
            js("audio.pause();document.querySelector('[data-page=statsPage]').click()");
            waitFor("!byId('statsPage').hidden && byId('statMinutes').textContent!=='0' && byId('statTrack').textContent!==tr('Jeszcze tu cicho')");
        }finally{
            js("audio.pause()");
            test.runOnMainSync(activity::finish);
            context.getContentResolver().delete(uri,null,null);
        }
    }
    @Test public void playsAudioAndAdvancesWhileActivityIsInBackground() throws Exception {
        Uri uri=tone(6);
        MainActivity activity=openPlayer();
        java.lang.reflect.Field serviceField=MainActivity.class.getDeclaredField("nativePlayer");
        serviceField.setAccessible(true);
        try{
            String start="if(typeof window.nativeUpdate==='function' && !window.fixtureStarted){"
                +"window.fixtureStarted=true;renderSongs(['Pierwszy','Drugi'].map(name=>({name,artist:'Test',documentUri:"
                +JSONObject.quote(uri.toString())+"})));document.querySelector('#results .songline button').click()}";
            PlaybackService playingService=null;
            long deadline=SystemClock.elapsedRealtime()+35000;
            while(SystemClock.elapsedRealtime()<deadline){
                test.runOnMainSync(()->view.evaluateJavascript(start,null));
                PlaybackService candidate=(PlaybackService)serviceField.get(activity);
                if(candidate!=null){
                    java.util.concurrent.atomic.AtomicReference<JSONObject> sampled=new java.util.concurrent.atomic.AtomicReference<>();
                    test.runOnMainSync(()->sampled.set(candidate.snapshot()));
                    if(sampled.get().optBoolean("playing") && sampled.get().optLong("ms")>150){playingService=candidate;break;}
                }
                SystemClock.sleep(150);
            }
            assertNotNull("First fixture did not produce advancing native playback",playingService);
            final PlaybackService service=playingService;
            long before=ListeningStats.get(context).snapshot().getLong("totalMs");
            test.runOnMainSync(()->activity.moveTaskToBack(true));
            long end=SystemClock.elapsedRealtime()+22000;
            JSONObject state=new JSONObject();
            while(SystemClock.elapsedRealtime()<end){
                CompletableFuture<JSONObject> result=new CompletableFuture<>();
                test.runOnMainSync(()->result.complete(service.snapshot()));
                state=result.get();
                if(state.optInt("index")==1 && state.optBoolean("playing") && state.optLong("ms")>1800){
                    assertTrue("Background playback must accrue on the service",ListeningStats.get(context).snapshot().getLong("totalMs")>=before+2000);
                    return;
                }
                SystemClock.sleep(150);
            }
            fail("Second track did not continue in background: "+state);
        }finally{
            PlaybackService service=(PlaybackService)serviceField.get(activity);
            JSONObject stop=new JSONObject().put("command","stop");
            test.runOnMainSync(()->{if(service!=null)service.command(stop);activity.finish();});
            context.getContentResolver().delete(uri,null,null);
        }
    }
    @Test public void opensNextRemoteAudioOnlyNearTheTransition() throws Exception {
        Uri uri=tone(30);
        MainActivity activity=openPlayer();
        String remote="sc:0";
        long valid=SystemClock.elapsedRealtime()+90000;
        JSONObject source=new JSONObject().put("url",uri.toString()).put("protocol","https").put("validUntil",valid);
        java.lang.reflect.Field cache=AudioStreams.class.getDeclaredField("recent");
        cache.setAccessible(true);
        @SuppressWarnings("unchecked")
        android.util.LruCache<String,JSONObject> addresses=(android.util.LruCache<String,JSONObject>)cache.get(null);
        // A signed-address cache hit backed by an on-device WAV keeps this queue deterministic.
        addresses.put(remote,source);
        java.lang.reflect.Field bound=MainActivity.class.getDeclaredField("nativePlayer");
        java.lang.reflect.Field standby=PlaybackService.class.getDeclaredField("next");
        bound.setAccessible(true);standby.setAccessible(true);
        try{
            waitFor("typeof window.nativeUpdate==='function'");
            js("renderSongs([{name:'Current',documentUri:"+JSONObject.quote(uri.toString())+"},"
                +"{name:'Next',soundcloud:'sc:0',image:'mark.svg'}]);"
                +"document.querySelector('#results .songline button').click()");
            waitFor("nativeState.playing && nativeState.ms>=0");
            PlaybackService service=(PlaybackService)bound.get(activity);
            assertNotNull(service);
            boolean resolved=false;
            long end=SystemClock.elapsedRealtime()+10000;
            while(SystemClock.elapsedRealtime()<end){
                java.util.concurrent.atomic.AtomicBoolean observed=new java.util.concurrent.atomic.AtomicBoolean();
                test.runOnMainSync(()->{
                    try{
                        Object slot=standby.get(service);
                        if(slot==null)return;
                        java.lang.reflect.Field item=slot.getClass().getDeclaredField("item");
                        item.setAccessible(true);
                        if(item.get(slot)==null)return;
                        java.lang.reflect.Field field=slot.getClass().getDeclaredField("player");
                        field.setAccessible(true);
                        androidx.media3.common.Player player=(androidx.media3.common.Player)field.get(slot);
                        assertEquals(androidx.media3.common.Player.STATE_IDLE,player.getPlaybackState());
                        assertEquals(0,player.getMediaItemCount());
                        observed.set(true);
                    }catch(ReflectiveOperationException e){throw new AssertionError(e);}
                });
                if(observed.get()){resolved=true;break;}
                SystemClock.sleep(120);
            }
            assertTrue("Next address should be warm without opening the audio",resolved);
            js("nativeCommand('seek',{ms:27700})");
            waitFor("nativeState.index===1 && nativeState.playing && nativeState.duration>=29000");
        }finally{
            js("nativeCommand('stop')");
            test.runOnMainSync(activity::finish);
            AudioStreams.invalidate(remote,source);
            context.getContentResolver().delete(uri,null,null);
        }
    }

    @Test public void fetchesMissingPlaylistCoversOnlyWhenVisible() throws Exception {
        MainActivity activity=openPlayer();
        try{
            waitFor("typeof drawCover==='function'");
            js("window.coverReads=0;const realFetch=window.fetch;"
                +"window.fetch=(url,...args)=>String(url).startsWith('/art?')"
                +"?(++coverReads,Promise.resolve({json:async()=>({})})):realFetch(url,...args);"
                +"window.coverBox=document.createElement('div');coverBox.hidden=true;document.body.append(coverBox);"
                +"for(let n=0;n<40;n++){const img=new Image();img.loading='lazy';coverBox.append(img);"
                +"drawCover(img,{soundcloud:'sc:'+n,name:'Cover'});}");
            SystemClock.sleep(350);
            assertEquals("0",js("coverReads"));
            js("coverBox.firstChild.style.cssText='position:fixed;top:10px;left:10px;width:50px;height:50px';"
                +"document.body.append(coverBox.firstChild)");
            waitFor("coverReads===1");
            assertEquals("\"https://i1.sndcdn.com/artworks-123-large.jpg\"",
                    js("coverUrl('https://i1.sndcdn.com/artworks-123-original.png',true)"));
        }finally{
            test.runOnMainSync(activity::finish);
        }
    }

    @Test public void recommendsFromSavedTracksAndShowsDurationsBeforePlayback() throws Exception {
        MainActivity activity=openPlayer();
        try {
            waitFor("typeof window.nativeUpdate==='function'");
            js("window.savedTestLists=playlists;window.savedFeed=localStorage.getItem(feedStore);stopDiscovery();"
                +"feedCache=null;feedPaint='';window.catalogCalls=[];"
                +"const fixture=(id,name,ms,seed)=>({soundcloud:'sc:'+id,name,artist:'Artist '+id,image:'mark.svg',durationMs:ms,seed});"
                +"const one=fixture(11,'Saved',0),two=fixture(22,'Second',125000);"
                +"playlists=[{name:'Cardio',tracks:[one,two]}];"
                +"const originFetch=window.fetch;window.fetch=async (url,...args)=>{catalogCalls.push(String(url));"
                +"if(url.startsWith('/related?'))return {json:async()=>[one,fixture(33,'New',83000,'sc:11'),"
                +"fixture(33,'New',83000,'sc:22'),fixture(44,'Long',3661000,'sc:22')]};"
                +"if(url.startsWith('/track-info?'))return {json:async()=>[fixture(11,'Saved',201000)]};"
                +"if(url.startsWith('/catalog?'))return {json:async()=>[fixture(55,'Find me',93000)]};"
                +"return originFetch(url,...args)}; load('');");
            waitFor("document.querySelectorAll('#feedRows .songline').length===2");
            assertEquals("true", js("[...document.querySelectorAll('#feedRows time')].map(n=>n.textContent).sort().join(',')==='1:23,1:01:01'.split(',').sort().join(',')"));
            assertEquals("true", js("!byId('feedRows').textContent.includes('Saved')"));
            js("document.querySelector('[data-page=libraryPage]').click();byId('libraryCards').firstChild.click()");
            waitFor("byId('tracks').querySelector('time')?.textContent==='3:21'");
            assertEquals("125000", js("JSON.parse(localStorage.getItem('playlists'))[0].tracks[1].durationMs"));
            assertEquals("201000", js("JSON.parse(localStorage.getItem('playlists'))[0].tracks[0].durationMs"));
            js("document.querySelector('[data-page=searchPage]').click();load('Find me')");
            waitFor("byId('results').querySelector('time')?.textContent==='1:33'");
            assertEquals("true", js("backToFeed()"));
            waitFor("!byId('discovery').hidden && byId('feedRows').children.length===2");
            assertEquals("1", js("catalogCalls.filter(u=>u.startsWith('/related?')).length"));
            assertEquals("false", js("catalogCalls.some(u=>u.startsWith('/listen')||u.startsWith('/resolve'))"));
            js("window.fixtureQueue=null;play=(list,i)=>{fixtureQueue=list[i].name};byId('feedRows').querySelector('button').click()");
            assertEquals("true",js("['Long','New'].includes(fixtureQueue)"));
        } finally {
            js("stopDiscovery();if(window.savedTestLists){playlists=savedTestLists;persist(false);}"
                +"if(window.savedFeed)localStorage.setItem(feedStore,savedFeed);else localStorage.removeItem(feedStore)");
            test.runOnMainSync(activity::finish);
        }
    }

    /** Web storage can be lost or damaged. The app folder must bring the library back. */
    @Test public void restoresPlaylistsAndAppearanceWhenWebStorageIsDamaged() throws Exception {
        MainActivity activity=openPlayer();
        try {
            waitFor("typeof restoreLibrary==='function' && copiesReady");
            js("window.savedTestLists=playlists;window.savedLook=look;"
                +"playlists=[{name:'Ocalona',tracks:[{name:'A',artist:'B',soundcloud:'sc:9',durationMs:60000}]}];persist(false);changeLook({tint:20,auto:false})");
            waitFor("readStored('look')?.tint===20");
            // Wait until the app folder holds this state.
            long end=SystemClock.elapsedRealtime()+10000;
            LibraryCopy copy=new LibraryCopy(new java.io.File(context.getFilesDir(),"library"));
            while(!(copy.read().contains("Ocalona") && copy.read().contains("\"tint\":20")) && SystemClock.elapsedRealtime()<end)SystemClock.sleep(100);
            js("sessionStorage.testLists=JSON.stringify(savedTestLists);sessionStorage.testLook=JSON.stringify(savedLook);"
                +"localStorage.setItem('playlists','[{\"name\":');localStorage.removeItem('look');localStorage.removeItem('libraryRevision');window.staleDocument=true");
            // The app blocks navigation that the page starts itself.
            test.runOnMainSync(view::reload);
            waitFor("!window.staleDocument && typeof restoreLibrary==='function' && copiesReady");
            assertEquals("\"Ocalona\"",js("playlists[0].name"));
            assertEquals("\"Ocalona\"",js("readStored('playlists')[0].name"));
            assertEquals("20",js("String(look.tint)").replace("\"",""));
        } finally {
            js("playlists=JSON.parse(sessionStorage.testLists||'[]');persist(false);keep('look',JSON.parse(sessionStorage.testLook||'null')||lookDefaults);copyLibrary(true)");
            SystemClock.sleep(500);
            test.runOnMainSync(activity::finish);
        }
    }
    /** The page loads again in the chosen language, comes back to the settings and keeps the playlists. */
    @Test public void changesLanguage() throws Exception {
        MainActivity activity=openPlayer();
        try {
            waitFor("typeof showCinema==='function' && copiesReady");
            js("window.savedTestLists=playlists;sessionStorage.testLists=JSON.stringify(playlists);playlists=[{name:'Zostaje',tracks:[]}];persist(false)");
            for(String[] step:new String[][]{{"pl","Ustawienia","Szukaj"},{"en","Settings","Search"},{"","Settings","Search"}}) {
                js("window.staleDocument=true;document.querySelector('[data-language=\""+step[0]+"\"]').click()");
                waitFor("!window.staleDocument && typeof showCinema==='function' && copiesReady && !byId('settingsPage').hidden");
                assertEquals("\""+step[1]+"\"",js("byId('settingsHeading').textContent"));
                assertEquals("\""+step[2]+"\"",js("document.querySelector('[data-page=searchPage]').textContent.trim()"));
                assertEquals("\""+step[0]+"\"",js("language"));
                assertEquals("\"Zostaje\"",js("playlists[0].name"));
            }
        } finally {
            js("playlists=JSON.parse(sessionStorage.testLists||'[]');persist(false);keep('language','');copyLibrary(true)");
            SystemClock.sleep(500);
            test.runOnMainSync(activity::finish);
        }
    }
    @Test public void opensFullScreenPlayerAndLeavesItWithBack() throws Exception {
        MainActivity activity=openPlayer();
        try {
            waitFor("typeof showCinema==='function' && copiesReady");
            js("showPage('playerPage');byId('cinema').click()");
            waitFor("document.body.classList.contains('cinema') && getComputedStyle(document.querySelector('footer')).display==='none'");
            test.runOnMainSync(activity::onBackPressed);
            waitFor("!document.body.classList.contains('cinema') && !byId('playerPage').hidden");
            assertFalse(activity.isFinishing());
        } finally { test.runOnMainSync(activity::finish); }
    }
}

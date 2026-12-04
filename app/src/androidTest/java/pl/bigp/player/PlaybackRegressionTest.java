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
    private Uri tone() throws Exception {
        int rate=16000,samples=rate*6;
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
        Uri uri=tone();
        MainActivity activity=openPlayer();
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
        }finally{
            js("audio.pause()");
            test.runOnMainSync(activity::finish);
            context.getContentResolver().delete(uri,null,null);
        }
    }
    @Test public void playsAudioAndAdvancesWhileActivityIsInBackground() throws Exception {
        Uri uri=tone();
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
            test.runOnMainSync(()->activity.moveTaskToBack(true));
            long end=SystemClock.elapsedRealtime()+22000;
            JSONObject state=new JSONObject();
            while(SystemClock.elapsedRealtime()<end){
                CompletableFuture<JSONObject> result=new CompletableFuture<>();
                test.runOnMainSync(()->result.complete(service.snapshot()));
                state=result.get();
                if(state.optInt("index")==1 && state.optBoolean("playing") && state.optLong("ms")>1800)return;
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

    @Test public void measuresTwoRemoteTracks() throws Exception {
        MainActivity activity=openPlayer();
        java.lang.reflect.Field field=MainActivity.class.getDeclaredField("nativePlayer");
        field.setAccessible(true);
        try{
            waitFor("typeof window.nativeUpdate==='function'");
            int uid=android.os.Process.myUid();
            long rx=android.net.TrafficStats.getUidRxBytes(uid),tx=android.net.TrafficStats.getUidTxBytes(uid);
            assertTrue("UID traffic counters unavailable",rx>=0 && tx>=0);
            long start=SystemClock.elapsedRealtime();
            js("const probeSongs=[{name:'The Following',artist:'The 80m',soundcloud:'sc:343609555'},"
                +"{name:'Mezzo Valzer',artist:'Giovanni Sarani',soundcloud:'sc:583011102'}];"
                +"renderSongs(probeSongs);document.querySelector('#results .songline button').click()");
            for(int part=0;part<2;part++){
                if(part==1)js("byId('next').click()");
                long deadline=SystemClock.elapsedRealtime()+105000;
                boolean reached=false;
                JSONObject state=null;
                while(SystemClock.elapsedRealtime()<deadline){
                    PlaybackService service=(PlaybackService)field.get(activity);
                    if(service!=null){
                        CompletableFuture<JSONObject> f=new CompletableFuture<>();
                        test.runOnMainSync(()->f.complete(service.snapshot()));
                        state=f.get();
                        if(state.optInt("index",-1)==part && state.optBoolean("playing") && state.optLong("ms")>=30000){
                            reached=true;break;
                        }
                    }
                    if("true".equals(js("index==="+part+" && !nativeToken && !audio.paused && audio.currentTime>=30"))){
                        reached=true;break;
                    }
                    SystemClock.sleep(300);
                }
                assertTrue("Track "+part+" failed to play 30 seconds; snapshot="+state+"; UI="+js("byId('status').textContent"),reached);
                android.util.Log.i("LunoraTraffic","part="+(part+1)+" elapsed_ms="+(SystemClock.elapsedRealtime()-start)
                    +" rx="+(android.net.TrafficStats.getUidRxBytes(uid)-rx)+" tx="+(android.net.TrafficStats.getUidTxBytes(uid)-tx));
            }
        }finally{
            js("audio.pause();nativeCommand('stop')");
            test.runOnMainSync(activity::finish);
        }
    }
}

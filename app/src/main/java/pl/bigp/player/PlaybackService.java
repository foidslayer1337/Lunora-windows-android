package pl.bigp.player;

import android.app.*;
import android.content.*;
import android.graphics.Bitmap;
import android.media.*;
import android.media.audiofx.Equalizer;
import android.media.session.*;
import androidx.media3.common.MediaItem;
import androidx.media3.common.C;
import androidx.media3.common.MimeTypes;
import androidx.media3.common.PlaybackException;
import androidx.media3.common.Player;
import androidx.media3.datasource.DefaultDataSource;
import androidx.media3.datasource.DefaultHttpDataSource;
import androidx.media3.exoplayer.ExoPlayer;
import androidx.media3.exoplayer.DefaultLoadControl;
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory;
import androidx.media3.exoplayer.source.ProgressiveMediaSource;
import android.os.*;
import org.json.*;
import java.util.*;
import java.util.concurrent.*;

public class PlaybackService extends Service {
    interface Listener { void changed(); }
    Listener listener;
    final class LocalBinder extends Binder { PlaybackService service(){return PlaybackService.this;} }
    private final LocalBinder binder=new LocalBinder();
    private final Handler main=new Handler(Looper.getMainLooper());
    private static final long NEXT_LEAD_MS=6000;
    private final Runnable warmNext=this::scheduleWarmup;
    private final ExecutorService resolver=Executors.newFixedThreadPool(2);
    private final ExecutorService artWorker=Executors.newSingleThreadExecutor();
    private MediaSession session;
    private AudioManager manager;
    private AudioFocusRequest focus;
    private final BroadcastReceiver unplugged=new BroadcastReceiver(){
        @Override public void onReceive(Context context,Intent intent){if(current!=null)pause();}
    };
    private final AudioManager.OnAudioFocusChangeListener focusListener=value->{
        if(value==AudioManager.AUDIOFOCUS_LOSS || value==AudioManager.AUDIOFOCUS_LOSS_TRANSIENT){focused=false;pause();}
    };
    private JSONArray tracks=new JSONArray(), gains=new JSONArray();
    private String token="",error="",playlist="",artUrl="";
    private int index=-1;
    private boolean wanted,started,focused;
    private Slot current,next;
    private ListeningStats stats;
    private Bitmap art;
    private Equalizer equalizer;
    private static final int NOTICE=23;
    private final class Slot {
        final String id;
        final DefaultHttpDataSource.Factory http=new DefaultHttpDataSource.Factory();
        final ExoPlayer player=new ExoPlayer.Builder(PlaybackService.this)
            .setMediaSourceFactory(new DefaultMediaSourceFactory(new DefaultDataSource.Factory(PlaybackService.this,http)))
            .setLoadControl(new DefaultLoadControl.Builder().setBufferDurationsMs(6000,12000,900,1800)
                .setPrioritizeTimeOverSizeThresholds(true).build())
            .setWakeMode(C.WAKE_MODE_LOCAL).build();
        JSONObject source;
        MediaItem item;
        boolean ready,preparing;
        volatile boolean closed;
        Slot(String id){this.id=id;}
        void close(){closed=true;player.release();}
    }
    private JSONObject track(int i){return tracks.optJSONObject(i);}
    private String id(int i){JSONObject t=track(i);return t==null?"":t.optString("soundcloud",t.optString("video",t.optString("documentUri")));}
    @Override public IBinder onBind(Intent intent){return binder;}
    @Override public int onStartCommand(Intent intent,int flags,int startId){return START_NOT_STICKY;}
    @Override public void onCreate(){
        super.onCreate();
        stats=ListeningStats.get(this);
        manager=(AudioManager)getSystemService(AUDIO_SERVICE);
        if(Build.VERSION.SDK_INT>=26){
            getSystemService(NotificationManager.class).createNotificationChannel(new NotificationChannel("playback",getString(R.string.playback),NotificationManager.IMPORTANCE_LOW));
            focus=new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(attributes()).setOnAudioFocusChangeListener(focusListener).build();
        }
        IntentFilter filter=new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY);
        if(Build.VERSION.SDK_INT>=33)registerReceiver(unplugged,filter,Context.RECEIVER_NOT_EXPORTED);
        else registerReceiver(unplugged,filter);
        session=new MediaSession(this,"Lunora stream");
        session.setCallback(new MediaSession.Callback(){
            @Override public void onPlay(){resume();}
            @Override public void onPause(){pause();}
            @Override public void onSeekTo(long ms){seek(ms);}
            @Override public void onSkipToNext(){select(index+1);}
            @Override public void onSkipToPrevious(){select(index-1);}
            @Override public void onStop(){clear();}
        });
    }
    private AudioAttributes attributes(){return new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build();}
    void command(JSONObject data){
        switch(data.optString("command")){
            case "snapshot": changed();break;
            case "queue":
                JSONArray list=data.optJSONArray("tracks");
                int selected=data.optInt("index",-1);
                if(list==null || selected<0 || selected>=list.length())return;
                tracks=list;playlist=data.optString("playlist");token=data.optString("token");gains=data.optJSONArray("eq");
                if(!started){startService(new Intent(this,PlaybackService.class));started=true;}
                select(selected);break;
            case "reorder":
                if(token.equals(data.optString("token")) && current!=null){
                    JSONArray order=data.optJSONArray("tracks");int pos=data.optInt("index",-1);
                    if(order!=null && order.optJSONObject(pos)!=null){tracks=order;index=pos;prepareNext();publish();}
                }break;
            case "select": if(token.equals(data.optString("token")))select(data.optInt("index",-1));break;
            case "pause":pause();break;
            case "resume":resume();break;
            case "seek":seek(data.optLong("ms"));break;
            case "art":if(current!=null && token.equals(data.optString("token")) && index==data.optInt("index"))loadArt(current,data.optString("image"));break;
            case "eq":gains=data.optJSONArray("eq");applyEq();break;
            case "stop":clear();break;
        }
    }
    private void select(int pos){
        if(pos<0 || pos>=tracks.length())return;
        stats.stopped(this);
        main.removeCallbacks(warmNext);
        releaseEq();
        if(current!=null)current.close();
        index=pos;wanted=true;error="";art=null;artUrl="";
        if(next!=null && next.id.equals(id(pos))){current=next;next=null;}
        else{dropNext();current=create(pos);}
        session.setActive(true);
        metadata();publish();
        if(!focused){
            focused=(Build.VERSION.SDK_INT>=26?manager.requestAudioFocus(focus):manager.requestAudioFocus(focusListener,AudioManager.STREAM_MUSIC,AudioManager.AUDIOFOCUS_GAIN))==AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
            if(!focused){wanted=false;publish();}
        }
        loadArt(current,track(pos).optString("image"));
        if(current.ready)startReady();
        else prepareAudio(current);
    }
    private Slot create(int pos){
        Slot slot=new Slot(id(pos));
        slot.player.addListener(new Player.Listener(){
            @Override public void onPlaybackStateChanged(int state){
                if(slot.closed)return;
                if(state==Player.STATE_READY){
                    slot.ready=true;
                    if(slot==current)startReady();
                }else if(state==Player.STATE_ENDED && slot==current){
                    if(index+1<tracks.length())select(index+1);
                    else{wanted=false;publish();}
                }
            }
            @Override public void onIsPlayingChanged(boolean playing){
                if(!slot.closed && slot==current){
                    if(playing)stats.playing(PlaybackService.this,track(index));else stats.stopped(PlaybackService.this);
                    scheduleWarmup();publish();
                }
            }
            @Override public void onPlayerError(PlaybackException ex){
                android.util.Log.w("LunoraPlayback","Player error: "+ex.getErrorCodeName());
                if(ex.errorCode==PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS)AudioStreams.invalidate(slot.id,slot.source);
                failed(slot);
            }
        });
        if(slot.id.startsWith("content://")){
            slot.item=MediaItem.fromUri(slot.id);
            prepareAudio(slot);
        }else{
            resolveRemote(slot);
        }
        return slot;
    }
    private void resolveRemote(Slot slot){
        resolver.execute(()->{
            try{
                if(slot.closed)return;
                JSONObject info=AudioStreams.resolve(this,slot.id);
                Map<String,String> headers=new HashMap<>();
                JSONObject h=info.optJSONObject("http_headers");
                if(h!=null)for(Iterator<String> it=h.keys();it.hasNext();){String k=it.next();headers.put(k,h.getString(k));}
                String url=info.getString("url");
                boolean hls=info.optString("protocol").startsWith("m3u8");
                main.post(()->{if(slot.closed)return;try{
                    slot.http.setDefaultRequestProperties(headers);
                    MediaItem.Builder item=new MediaItem.Builder().setUri(url);
                    if(hls)item.setMimeType(MimeTypes.APPLICATION_M3U8);
                    slot.source=info;slot.item=item.build();
                    if(slot==current)prepareAudio(slot);
                    else scheduleWarmup();
                }catch(Exception e){failed(slot);}});
            }catch(Exception e){main.post(()->failed(slot));}
        });
    }
    private void prepareAudio(Slot slot){
        if(slot.preparing || slot.item==null || slot.closed)return;
        if(slot.source!=null && !AudioStreams.isFresh(slot.source)){
            slot.item=null;
            resolveRemote(slot);
            return;
        }
        slot.preparing=true;
        if(slot.source!=null && !slot.source.optString("protocol").startsWith("m3u8")){
            // A progressive read otherwise waits up to 1 MiB before checking the time buffer.
            slot.player.setMediaSource(new ProgressiveMediaSource.Factory(new DefaultDataSource.Factory(this,slot.http))
                .setContinueLoadingCheckIntervalBytes(32*1024).createMediaSource(slot.item));
        }else slot.player.setMediaItem(slot.item);
        slot.player.prepare();
    }
    private void failed(Slot slot){
        if(slot.closed)return;
        if(slot==current){stats.stopped(this);wanted=false;error=getString(R.string.playback_failed);slot.ready=false;publish();}
        else if(slot==next)dropNext();
    }
    private void prepareNext(){
        String target=id(index+1);
        if(next==null || !next.id.equals(target)){
            dropNext();
            if(!target.isEmpty())next=create(index+1);
        }
        scheduleWarmup();
    }
    private void scheduleWarmup(){
        main.removeCallbacks(warmNext);
        if(current==null || next==null || next.preparing || !wanted || !current.player.isPlaying())return;
        long duration=current.player.getDuration();
        if(duration<=0)return;
        long delay=duration-current.player.getCurrentPosition()-NEXT_LEAD_MS;
        if(delay>0)main.postDelayed(warmNext,delay);
        else prepareAudio(next);
    }
    private void dropNext(){main.removeCallbacks(warmNext);if(next!=null){next.close();next=null;}}
    private void startReady(){
        try{applyEq();if(wanted)current.player.play();prepareNext();publish();}catch(RuntimeException e){failed(current);}
    }
    private void resume(){
        if(current==null)return;
        if(!error.isEmpty()){select(index);return;}
        if(!focused)focused=(Build.VERSION.SDK_INT>=26?manager.requestAudioFocus(focus):manager.requestAudioFocus(focusListener,AudioManager.STREAM_MUSIC,AudioManager.AUDIOFOCUS_GAIN))==AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
        wanted=focused;if(current.ready)startReady();else publish();
    }
    private void pause(){wanted=false;if(current!=null && current.ready)current.player.pause();publish();}
    private void seek(long ms){if(current!=null && current.ready){current.player.seekTo((int)Math.min(Integer.MAX_VALUE,Math.max(0,ms)));scheduleWarmup();publish();}}
    private void releaseEq(){if(equalizer!=null){equalizer.release();equalizer=null;}}
    private void applyEq(){
        if(current==null || !current.ready || gains==null)return;
        try{
            if(current.player.getAudioSessionId()<=0)return;
            if(equalizer==null)equalizer=new Equalizer(0,current.player.getAudioSessionId());
            int[] frequencies={60,150,400,1000,2400,15000};
            short[] range=equalizer.getBandLevelRange();
            for(short b=0;b<equalizer.getNumberOfBands();b++){
                double hz=equalizer.getCenterFreq(b)/1000d;int closest=0;
                for(int i=1;i<frequencies.length;i++)if(Math.abs(Math.log(hz/frequencies[i]))<Math.abs(Math.log(hz/frequencies[closest])))closest=i;
                equalizer.setBandLevel(b,(short)Math.max(range[0],Math.min(range[1],100*gains.optInt(closest))));
            }
            equalizer.setEnabled(gains.length()>0);
        }catch(RuntimeException ignored){releaseEq();}
    }
    private void loadArt(Slot slot,String src){
        String normalized=MainActivity.coverUrl(src);
        if(normalized.isEmpty() || normalized.equals(artUrl))return;
        artUrl=normalized;
        artWorker.execute(()->{if(slot.closed)return;try{Bitmap image=MainActivity.readArt(normalized);main.post(()->{if(slot==current && image!=null && normalized.equals(artUrl)){art=image;metadata();publish();}});}catch(Exception ignored){}});
    }
    private void metadata(){
        JSONObject t=track(index);if(t==null)return;
        MediaMetadata.Builder b=new MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE,t.optString("name")).putString(MediaMetadata.METADATA_KEY_ARTIST,t.optString("artist"))
            .putLong(MediaMetadata.METADATA_KEY_DURATION,current.ready?current.player.getDuration():-1);
        if(art!=null)b.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART,art).putBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON,art);
        session.setMetadata(b.build());
    }
    JSONObject restore(){
        JSONObject s=snapshot();try{s.put("tracks",tracks).put("playlist",playlist);}catch(JSONException ignored){}return s;
    }
    JSONObject snapshot(){
        JSONObject data=new JSONObject();try{
            boolean ready=current!=null && current.ready;
            data.put("token",token).put("index",index).put("ready",ready).put("playing",ready && current.player.isPlaying()).put("wanted",wanted).put("error",error)
                .put("ms",ready?current.player.getCurrentPosition():0).put("duration",ready?current.player.getDuration():0);
        }catch(Exception ignored){}return data;
    }
    private void changed(){if(listener!=null)listener.changed();}
    private void publish(){
        if(current==null)return;
        JSONObject s=snapshot();boolean playing=s.optBoolean("playing");
        long actions=PlaybackState.ACTION_PLAY|PlaybackState.ACTION_PAUSE|PlaybackState.ACTION_PLAY_PAUSE;
        if(index>0)actions|=PlaybackState.ACTION_SKIP_TO_PREVIOUS;
        if(index+1<tracks.length())actions|=PlaybackState.ACTION_SKIP_TO_NEXT;
        if(current.ready)actions|=PlaybackState.ACTION_SEEK_TO;
        int state=!error.isEmpty()?PlaybackState.STATE_ERROR:playing?PlaybackState.STATE_PLAYING:wanted?PlaybackState.STATE_BUFFERING:PlaybackState.STATE_PAUSED;
        session.setPlaybackState(new PlaybackState.Builder().setActions(actions).setState(state,s.optLong("ms"),playing?1:0).build());
        metadata();
        Notification.Builder b=Build.VERSION.SDK_INT>=26?new Notification.Builder(this,"playback"):new Notification.Builder(this);
        Intent open=new Intent(this,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP|Intent.FLAG_ACTIVITY_CLEAR_TOP);
        b.setSmallIcon(android.R.drawable.ic_media_play).setContentTitle(track(index).optString("name")).setContentText(track(index).optString("artist"))
            .setContentIntent(PendingIntent.getActivity(this,0,open,PendingIntent.FLAG_IMMUTABLE)).setOnlyAlertOnce(true).setShowWhen(false).setVisibility(Notification.VISIBILITY_PUBLIC)
            .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()));
        if(art!=null)b.setLargeIcon(art);
        startForeground(NOTICE,b.build());changed();
    }
    private void clear(){
        stats.stopped(this);
        if(current!=null){releaseEq();current.close();current=null;}dropNext();index=-1;token="";tracks=new JSONArray();wanted=false;
        if(focused){if(Build.VERSION.SDK_INT>=26)manager.abandonAudioFocusRequest(focus);else manager.abandonAudioFocus(focusListener);focused=false;}
        session.setActive(false);stopForeground(true);if(started){started=false;stopSelf();}changed();
    }
    @Override public void onTaskRemoved(Intent intent){if(!wanted)clear();super.onTaskRemoved(intent);}
    @Override public void onDestroy(){unregisterReceiver(unplugged);clear();session.release();resolver.shutdownNow();artWorker.shutdownNow();super.onDestroy();}
}

package pl.bigp.player;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.webkit.*;
import androidx.webkit.WebViewAssetLoader;

public class MainActivity extends Activity {
    private final java.util.Map<String,org.json.JSONObject> streams = new java.util.concurrent.ConcurrentHashMap<>();
    private android.media.session.MediaSession session;
    private android.app.NotificationManager notifications;
    private Uri selectedFile;
    private String selectedArtKey;
    private ValueCallback<Uri[]> selection;
    private WebView view;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        getSharedPreferences("spotify", MODE_PRIVATE).edit().clear().apply();
        WebViewAssetLoader loader = new WebViewAssetLoader.Builder()
            .addPathHandler("/assets/", new WebViewAssetLoader.AssetsPathHandler(this)).build();
        view = new WebView(this);
        view.getSettings().setJavaScriptEnabled(true);
        view.getSettings().setMediaPlaybackRequiresUserGesture(false);
        view.getSettings().setDomStorageEnabled(true);
        view.getSettings().setAllowFileAccess(false);
        view.setWebViewClient(new WebViewClient() {
            @Override public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest request) {
                Uri uri = request.getUrl();
                if ("https".equals(uri.getScheme()) && "appassets.androidplatform.net".equals(uri.getHost())
                        && "/catalog".equals(uri.getPath())) return searchMusic(uri.getQueryParameter("q"));
                if ("https".equals(uri.getScheme()) && "appassets.androidplatform.net".equals(uri.getHost())) {
                    if ("/art".equals(uri.getPath())) return soundcloudArt(uri.getQueryParameter("id"));
                    if ("/local-art".equals(uri.getPath())) return localArt(uri.getQueryParameter("key"));
                    if ("/playlist".equals(uri.getPath())) return spotifyPlaylist(uri.getQueryParameter("id"));
                    if ("/spotify".equals(uri.getPath())) return spotify(uri.getQueryParameter("id"));
                    if ("/resolve".equals(uri.getPath())) return resolve(uri.getQueryParameter("id"));
                    if ("/listen".equals(uri.getPath())) return listen(uri.getQueryParameter("id"),request);
                }
                return loader.shouldInterceptRequest(uri);
            }
            @Override public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest request) {
                if (!request.isForMainFrame()) return false;
                Uri target = request.getUrl();
                if ("https".equals(target.getScheme()) && ("www.youtube.com".equals(target.getHost()) || "open.spotify.com".equals(target.getHost()))) {
                    try { startActivity(new Intent(Intent.ACTION_VIEW,target)); }
                    catch (android.content.ActivityNotFoundException ignored) { }
                }
                return true;
            }
            @Override public boolean shouldOverrideUrlLoading(WebView v, String url) {
                Uri target = Uri.parse(url);
                if ("https".equals(target.getScheme()) && ("www.youtube.com".equals(target.getHost()) || "open.spotify.com".equals(target.getHost()))) {
                    if (target.getPath() != null && target.getPath().startsWith("/embed/")) return false;
                    try { startActivity(new Intent(Intent.ACTION_VIEW,target)); }
                    catch (android.content.ActivityNotFoundException ignored) { }
                }
                return true;
            }
        });
        view.setWebChromeClient(new WebChromeClient() {
            @Override public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> callback, FileChooserParams params) {
                if (selection != null) selection.onReceiveValue(null);
                selection = callback;
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("audio/*")
                    .addCategory(Intent.CATEGORY_OPENABLE);
                startActivityForResult(intent, 1);
                return true;
            }
        });
        setupMedia();
        bindService(new Intent(this, PlaybackService.class), connection, BIND_AUTO_CREATE);
        android.widget.FrameLayout content = new android.widget.FrameLayout(this);
        content.setBackgroundColor(android.graphics.Color.rgb(16, 21, 34));
        content.setFitsSystemWindows(true);
        content.addView(view);
        setContentView(content);
        view.loadUrl("https://appassets.androidplatform.net/assets/index.html");
    }
    private WebResourceResponse resolve(String id) {
        try {
            org.json.JSONObject info = resolveInfo(this,id);
            boolean sc=id.startsWith("sc:");
            if(sc && info.optString("protocol").startsWith("m3u8"))
                return json(new org.json.JSONObject().put("ready",true).put("hls",info.getString("url")).put("image",artwork(info)).toString());
            streams.put(id,info);
            return json(new org.json.JSONObject().put("ready",true).put("image",artwork(info)).toString());
        } catch(Exception e) { return json("{\"ready\":false}"); }
    }
    static org.json.JSONObject resolveInfo(android.content.Context context,String id) throws Exception {
            boolean sc = id != null && id.matches("sc:[0-9]{1,16}");
            if (!sc && (id == null || !id.matches("[A-Za-z0-9_-]{11}"))) throw new IllegalArgumentException();
            com.yausername.youtubedl_android.YoutubeDL engine = com.yausername.youtubedl_android.YoutubeDL.getInstance();
            engine.init(context.getApplicationContext());
            com.yausername.youtubedl_android.YoutubeDLRequest command =
                new com.yausername.youtubedl_android.YoutubeDLRequest(sc ? "https://api.soundcloud.com/tracks/"+id.substring(3) : "https://www.youtube.com/watch?v="+id);
            command.addOption("-f",sc ? "bestaudio[protocol=https]/best[protocol=https]/bestaudio/best" : "bestaudio[protocol=https]");
            command.addOption("--no-playlist"); command.addOption("--dump-single-json");
            org.json.JSONObject info = new org.json.JSONObject(engine.execute(command).getOut());
            if (!info.getString("url").startsWith("https://")) throw new java.io.IOException();
            return info;
    }
    private WebResourceResponse listen(String id, WebResourceRequest request) {
        try {
            org.json.JSONObject info=streams.get(id);
            java.net.HttpURLConnection conn=(java.net.HttpURLConnection)new java.net.URL(info.getString("url")).openConnection();
            conn.setConnectTimeout(10000);conn.setReadTimeout(20000);
            org.json.JSONObject headers=info.optJSONObject("http_headers");
            if(headers!=null) {
                java.util.Iterator<String> keys=headers.keys();
                while(keys.hasNext()){String k=keys.next();conn.setRequestProperty(k,headers.getString(k));}
            }
            String range=request.getRequestHeaders().get("Range");
            if(range!=null)conn.setRequestProperty("Range",range);
            int code=conn.getResponseCode();
            if(code!=200 && code!=206){conn.disconnect();throw new java.io.IOException();}
            java.util.Map<String,String> response=new java.util.HashMap<>();
            for(String key:new String[]{"Accept-Ranges","Content-Range","Content-Length"})
                if(conn.getHeaderField(key)!=null)response.put(key,conn.getHeaderField(key));
            return new WebResourceResponse(conn.getContentType(),null,code,code==206?"Partial Content":"OK",response,
                new java.io.FilterInputStream(conn.getInputStream()){
                    @Override public void close() throws java.io.IOException {try{super.close();}finally{conn.disconnect();}}
                });
        } catch(Exception e) { return new WebResourceResponse("text/plain","UTF-8",503,"Unavailable",null,null); }
    }
    private WebResourceResponse spotifyPlaylist(String id){
        if(id==null || !id.matches("[A-Za-z0-9]{22}")) return json("{}");
        java.net.HttpURLConnection conn=null;
        try{
            conn=(java.net.HttpURLConnection)new java.net.URL("https://open.spotify.com/embed/playlist/"+id).openConnection();
            conn.setConnectTimeout(8000);conn.setReadTimeout(12000);
            StringBuilder page=new StringBuilder();
            try(java.io.Reader reader=new java.io.InputStreamReader(conn.getInputStream(),"UTF-8")){
                char[] buf=new char[8192];int n;
                while((n=reader.read(buf))!=-1){if(page.length()+n>5000000)throw new java.io.IOException();page.append(buf,0,n);}
            }
            int marker=page.indexOf("id=\"__NEXT_DATA__\"");
            if(marker<0)return json("{}");
            int begin=page.indexOf(">",marker)+1,end=page.indexOf("</script>",begin);
            org.json.JSONObject entity=new org.json.JSONObject(page.substring(begin,end)).getJSONObject("props")
                .getJSONObject("pageProps").getJSONObject("state").getJSONObject("data").getJSONObject("entity");
            org.json.JSONArray raw=entity.getJSONArray("trackList"),tracks=new org.json.JSONArray();
            for(int i=0;i<raw.length();i++){
                org.json.JSONObject t=raw.optJSONObject(i);
                if(t==null || !t.optString("uri").matches("spotify:track:[A-Za-z0-9]{22}"))continue;
                tracks.put(new org.json.JSONObject().put("id",t.getString("uri").substring(14))
                    .put("name",t.getString("title")).put("artist",t.optString("subtitle")));
            }
            return json(new org.json.JSONObject().put("name",entity.optString("title","Spotify"))
                .put("tracks",tracks).put("visible",raw.length()).toString());
        }catch(Exception e){return json("{}");}
        finally{if(conn!=null)conn.disconnect();}
    }
    private WebResourceResponse spotify(String id) {
        if(id==null || !id.matches("[A-Za-z0-9]{22}")) return json("{}");
        java.net.HttpURLConnection connection=null;
        try {
            connection=(java.net.HttpURLConnection)new java.net.URL("https://open.spotify.com/oembed?url=https://open.spotify.com/track/"+id).openConnection();
            connection.setConnectTimeout(6000);connection.setReadTimeout(8000);
            try(java.util.Scanner reader=new java.util.Scanner(connection.getInputStream(),"UTF-8")){
                return json(reader.useDelimiter("\\A").next());
            }
        } catch(Exception error){return json("{}");}
        finally{if(connection!=null)connection.disconnect();}
    }
    private WebResourceResponse searchMusic(String query) {
        try {
            if(query==null || query.trim().isEmpty() || query.length()>200) return json("[]");
            com.yausername.youtubedl_android.YoutubeDL engine=com.yausername.youtubedl_android.YoutubeDL.getInstance();
            engine.init(getApplicationContext());
            com.yausername.youtubedl_android.YoutubeDLRequest command=new com.yausername.youtubedl_android.YoutubeDLRequest("scsearch12:"+query);
            command.addOption("--flat-playlist");command.addOption("--dump-single-json");command.addOption("--socket-timeout","10");
            org.json.JSONArray entries=new org.json.JSONObject(engine.execute(command).getOut()).getJSONArray("entries");
            org.json.JSONArray result=new org.json.JSONArray();
            for(int i=0;i<entries.length();i++){
                org.json.JSONObject song=entries.optJSONObject(i);
                if(song==null || !song.optString("id").matches("[0-9]{1,16}"))continue;
                result.put(new org.json.JSONObject().put("soundcloud","sc:"+song.getString("id"))
                    .put("name",song.optString("title")).put("artist",song.optString("uploader","SoundCloud"))
                    .put("image",artwork(song)));
            }
            return json(result.toString());
        } catch(Exception error){return json("{\"unavailable\":true}");}
    }
    private WebResourceResponse soundcloudArt(String id){
        if(id==null || !id.matches("sc:[0-9]{1,16}"))return json("{}");
        java.net.HttpURLConnection conn=null;
        try{
            conn=(java.net.HttpURLConnection)new java.net.URL("https://soundcloud.com/oembed?format=json&url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F"+id.substring(3)).openConnection();
            conn.setConnectTimeout(5000);conn.setReadTimeout(6000);
            try(java.util.Scanner reader=new java.util.Scanner(conn.getInputStream(),"UTF-8")){
                return json(reader.useDelimiter("\\A").next());
            }
        }catch(Exception e){return json("{}");}
        finally{if(conn!=null)conn.disconnect();}
    }
    private String artwork(org.json.JSONObject item){
        String url=item.optString("thumbnail","");
        if(url.startsWith("https://")) return url;
        org.json.JSONArray images=item.optJSONArray("thumbnails");
        for(int i=images==null?-1:images.length()-1;i>=0;i--){
            org.json.JSONObject img=images.optJSONObject(i);
            if(img!=null && img.optString("url").startsWith("https://"))return img.optString("url");
        }
        return "";
    }

    private WebResourceResponse localArt(String key){
        Uri uri=selectedFile;
        if(uri==null || key==null || !key.equals(selectedArtKey))return json("{}");
        android.media.MediaMetadataRetriever tags=new android.media.MediaMetadataRetriever();
        try{
            tags.setDataSource(this,uri);
            byte[] raw=tags.getEmbeddedPicture();
            if(raw==null)return json("{}");
            android.graphics.BitmapFactory.Options opt=new android.graphics.BitmapFactory.Options();
            opt.inJustDecodeBounds=true;
            android.graphics.BitmapFactory.decodeByteArray(raw,0,raw.length,opt);
            opt.inJustDecodeBounds=false;opt.inSampleSize=1;
            while(Math.max(opt.outWidth,opt.outHeight)/opt.inSampleSize>384)opt.inSampleSize*=2;
            android.graphics.Bitmap bmp=android.graphics.BitmapFactory.decodeByteArray(raw,0,raw.length,opt);
            if(bmp==null)return json("{}");
            java.io.ByteArrayOutputStream bytes=new java.io.ByteArrayOutputStream();
            bmp.compress(android.graphics.Bitmap.CompressFormat.JPEG,75,bytes);bmp.recycle();
            return json(new org.json.JSONObject().put("image","data:image/jpeg;base64,"+
                android.util.Base64.encodeToString(bytes.toByteArray(),android.util.Base64.NO_WRAP)).toString());
        }catch(Exception e){return json("{}");}
        finally{try{tags.release();}catch(Exception ignored){}}
    }

    private PlaybackService nativePlayer;
    private org.json.JSONObject pending;
    private final PlaybackService.Listener observer = () -> {
        if(nativePlayer!=null && !isDestroyed() && !isFinishing() && view.isShown())
            view.evaluateJavascript("window.nativeUpdate?.("+nativePlayer.snapshot()+")",null);
    };
    private final android.content.ServiceConnection connection=new android.content.ServiceConnection(){
        public void onServiceConnected(android.content.ComponentName name,android.os.IBinder binder){
            nativePlayer=((PlaybackService.LocalBinder)binder).service();
            nativePlayer.listener=observer;
            if(pending!=null){org.json.JSONObject queued=pending;pending=null;dispatchNative(queued);}
            restoreNative();
        }
        public void onServiceDisconnected(android.content.ComponentName name){nativePlayer=null;}
    };
    private void dispatchNative(org.json.JSONObject data){
        try{nativePlayer.command(data);}
        catch(RuntimeException failure){
            android.util.Log.w("LunoraPlayback","Media command failed",failure);
            if(data.has("token"))view.evaluateJavascript("window.recoverPlayback?.("+org.json.JSONObject.quote(data.optString("token"))+","+data.optInt("index",-1)+")",null);
        }
    }
    private void restoreNative(){
        if(nativePlayer!=null)view.evaluateJavascript("window.nativeUpdate?.("+nativePlayer.restore()+")",null);
    }
    @Override protected void onResume(){super.onResume();if(nativePlayer!=null)observer.changed();}
    private void setupMedia(){
        notifications=(android.app.NotificationManager)getSystemService(NOTIFICATION_SERVICE);
        if(android.os.Build.VERSION.SDK_INT>=26) notifications.createNotificationChannel(
            new android.app.NotificationChannel("playback","Odtwarzanie",android.app.NotificationManager.IMPORTANCE_LOW));
        session=new android.media.session.MediaSession(this,"Lunora");
        session.setCallback(new android.media.session.MediaSession.Callback(){
            @Override public void onSeekTo(long ms){
                view.evaluateJavascript("window.seekFromSystem("+Math.max(0L,ms)+")",null);
            }
            @Override public void onPlay(){view.evaluateJavascript("audio.play().catch(()=>{})",null);}
            @Override public void onPause(){view.evaluateJavascript("audio.pause()",null);}
            @Override public void onSkipToNext(){view.evaluateJavascript("byId('next').click()",null);}
            @Override public void onSkipToPrevious(){view.evaluateJavascript("byId('prev').click()",null);}
        });
        if(androidx.webkit.WebViewFeature.isFeatureSupported(androidx.webkit.WebViewFeature.WEB_MESSAGE_LISTENER))
            androidx.webkit.WebViewCompat.addWebMessageListener(view,"LunoraMedia",
                java.util.Collections.singleton("https://appassets.androidplatform.net"),(v,message,origin,main,reply)->{
                    if(!main || isFinishing() || isDestroyed())return;
                    try{
                        org.json.JSONObject data=new org.json.JSONObject(message.getData());
                        if(data.has("command")){
                            if("queue".equals(data.optString("command"))){session.setActive(false);notifications.cancel(19);}
                            if(nativePlayer!=null && "restore".equals(data.optString("command"))) restoreNative();
                            else if(nativePlayer!=null)dispatchNative(data);
                            else if("stop".equals(data.optString("command")))pending=null;
                            else if("queue".equals(data.optString("command")))pending=data;
                        }else publish(data);
                    }catch(Exception ignored){}
                });
    }

    private final java.util.concurrent.ExecutorService artworkWorker=java.util.concurrent.Executors.newSingleThreadExecutor();
    private String artSource="";
    private android.graphics.Bitmap mediaArt;
    static android.graphics.Bitmap readArt(String src) throws Exception {
        byte[] bytes;
        if(src.startsWith("data:image/")){
            int comma=src.indexOf(',');
            if(comma<0 || src.length()>800000)return null;
            bytes=android.util.Base64.decode(src.substring(comma+1),android.util.Base64.DEFAULT);
        } else {
            java.net.URL url=new java.net.URL(src);
            if(!"https".equals(url.getProtocol()))return null;
            java.net.HttpURLConnection conn=(java.net.HttpURLConnection)url.openConnection();
            conn.setConnectTimeout(4000);conn.setReadTimeout(5000);
            try(java.io.InputStream in=conn.getInputStream();java.io.ByteArrayOutputStream out=new java.io.ByteArrayOutputStream()){
                byte[] buf=new byte[8192];int n;
                while((n=in.read(buf))!=-1){if(out.size()+n>4000000)return null;out.write(buf,0,n);}
                bytes=out.toByteArray();
            }finally{conn.disconnect();}
        }
        android.graphics.BitmapFactory.Options options=new android.graphics.BitmapFactory.Options();
        options.inJustDecodeBounds=true;android.graphics.BitmapFactory.decodeByteArray(bytes,0,bytes.length,options);
        options.inSampleSize=1;while(Math.max(options.outWidth,options.outHeight)/options.inSampleSize>512)options.inSampleSize*=2;
        options.inJustDecodeBounds=false;
        return android.graphics.BitmapFactory.decodeByteArray(bytes,0,bytes.length,options);
    }
    private void updateArt(String src){
        if(src.equals(artSource))return;
        artSource=src;mediaArt=null;
        if(src.isEmpty())return;
        artworkWorker.execute(()->{
            try{
                android.graphics.Bitmap bitmap=readArt(src);
                runOnUiThread(()->{
                    if(bitmap!=null && src.equals(artSource) && !isDestroyed() && !isFinishing()){
                        mediaArt=bitmap;
                        view.evaluateJavascript("publishMedia()",null);
                    }
                });
            }catch(Exception ignored){}
        });
    }
    private void publish(org.json.JSONObject song){
        if(!song.optBoolean("active")){notifications.cancel(19);session.setActive(false);return;}
        String title=song.optString("name"),artist=song.optString("artist");
        boolean playing=song.optBoolean("playing");
        long actions=android.media.session.PlaybackState.ACTION_PLAY_PAUSE |
            android.media.session.PlaybackState.ACTION_PLAY | android.media.session.PlaybackState.ACTION_PAUSE;
        if(song.optBoolean("next"))actions|=android.media.session.PlaybackState.ACTION_SKIP_TO_NEXT;
        if(song.optBoolean("prev"))actions|=android.media.session.PlaybackState.ACTION_SKIP_TO_PREVIOUS;
        if(song.optBoolean("seekable"))actions|=android.media.session.PlaybackState.ACTION_SEEK_TO;
        updateArt(song.optString("art"));
        android.media.MediaMetadata.Builder meta=new android.media.MediaMetadata.Builder();
        if(mediaArt!=null){
            meta.putBitmap(android.media.MediaMetadata.METADATA_KEY_ALBUM_ART,mediaArt);
            meta.putBitmap(android.media.MediaMetadata.METADATA_KEY_ART,mediaArt);
            meta.putBitmap(android.media.MediaMetadata.METADATA_KEY_DISPLAY_ICON,mediaArt);
        }
        session.setMetadata(meta
            .putString(android.media.MediaMetadata.METADATA_KEY_TITLE,title)
            .putString(android.media.MediaMetadata.METADATA_KEY_ARTIST,artist)
            .putLong(android.media.MediaMetadata.METADATA_KEY_DURATION,song.optLong("duration")).build());
        session.setPlaybackState(new android.media.session.PlaybackState.Builder().setActions(actions)
            .setState(playing?android.media.session.PlaybackState.STATE_PLAYING:android.media.session.PlaybackState.STATE_PAUSED,
                song.optLong("position"),playing?1f:0f).build());
        session.setActive(true);
        android.app.Notification.Builder note=android.os.Build.VERSION.SDK_INT>=26?
            new android.app.Notification.Builder(this,"playback"):new android.app.Notification.Builder(this);
        Intent open=new Intent(this,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP|Intent.FLAG_ACTIVITY_CLEAR_TOP);
        if(mediaArt!=null)note.setLargeIcon(mediaArt);
        note.setSmallIcon(android.R.drawable.ic_media_play).setContentTitle(title).setContentText(artist)
            .setContentIntent(android.app.PendingIntent.getActivity(this,0,open,android.app.PendingIntent.FLAG_IMMUTABLE))
            .setShowWhen(false).setOnlyAlertOnce(true).setOngoing(playing)
            .setVisibility(android.app.Notification.VISIBILITY_PUBLIC)
            .setStyle(new android.app.Notification.MediaStyle().setMediaSession(session.getSessionToken()));
        notifications.notify(19,note.build());
    }
    @Override public void onBackPressed(){
        view.evaluateJavascript("typeof backToShelf==='function' && backToShelf()", value->{
            if(!"true".equals(value))super.onBackPressed();
        });
    }
    @Override protected void onDestroy(){
        if(nativePlayer!=null)nativePlayer.listener=null;
        unbindService(connection);
        artworkWorker.shutdownNow();
        if(session!=null){session.release();notifications.cancel(19);}
        super.onDestroy();
    }
    private WebResourceResponse json(String value) {
        return new WebResourceResponse("application/json", "UTF-8",
                new java.io.ByteArrayInputStream(value.getBytes(java.nio.charset.StandardCharsets.UTF_8)));
    }
    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == 1 && selection != null) {
            selectedFile = result == RESULT_OK && data != null ? data.getData() : null;
            selectedArtKey = selectedFile == null ? "" : java.util.UUID.randomUUID().toString();
            if(selectedFile!=null){
                try{getContentResolver().takePersistableUriPermission(selectedFile,Intent.FLAG_GRANT_READ_URI_PERMISSION);}catch(SecurityException ignored){}
            }
            view.evaluateJavascript("window.pickedDocumentUri="+org.json.JSONObject.quote(selectedFile==null?"":selectedFile.toString()),null);
            view.evaluateJavascript("window.localArtKey="+org.json.JSONObject.quote(selectedArtKey),null);
            selection.onReceiveValue(result == RESULT_OK && data != null && data.getData() != null
                ? new Uri[]{data.getData()} : null);
            selection = null;
        }
    }
}

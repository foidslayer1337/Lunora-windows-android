package pl.bigp.player;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.webkit.*;
import androidx.webkit.WebViewAssetLoader;

public class MainActivity extends Activity {
    private final android.util.LruCache<String,org.json.JSONObject> streams = new android.util.LruCache<>(12);
    private android.media.session.MediaSession session;
    private android.app.NotificationManager notifications;
    private Uri selectedFile;
    private String selectedArtKey;
    private ValueCallback<Uri[]> selection;
    private WebView view;
    private LibraryCopy libraryCopy;
    private final java.util.concurrent.ExecutorService copyWorker = java.util.concurrent.Executors.newSingleThreadExecutor();
    private String insets = "";
    private static long rendererLost;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        getSharedPreferences("spotify", MODE_PRIVATE).edit().clear().apply();
        WebViewAssetLoader loader = new WebViewAssetLoader.Builder()
            .addPathHandler("/assets/", new WebViewAssetLoader.AssetsPathHandler(this)).build();
        libraryCopy = new LibraryCopy(new java.io.File(getFilesDir(), "library"));
        view = new WebView(this);
        view.setBackgroundColor(android.graphics.Color.TRANSPARENT);
        view.getSettings().setJavaScriptEnabled(true);
        view.getSettings().setMediaPlaybackRequiresUserGesture(false);
        view.getSettings().setDomStorageEnabled(true);
        view.getSettings().setAllowFileAccess(false);
        view.setWebViewClient(new WebViewClient() {
            @Override public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest request) {
                Uri uri = request.getUrl();
                if ("https".equals(uri.getScheme()) && "appassets.androidplatform.net".equals(uri.getHost())) {
                    switch (uri.getPath() == null ? "" : uri.getPath()) {
                        case "/catalog": case "/related": case "/track-info": case "/legacy-duration":
                            return catalogResponse(uri);
                        case "/waveform": return json(Waveform.read(uri.getQueryParameter("url")).toString());
                        case "/kept-library": return json(libraryCopy.read());
                        case "/light": return light(uri);
                        case "/listening-stats": return json(ListeningStats.get(MainActivity.this).snapshot().toString());
                        case "/local-info": return savedLocalInfo(uri.getQueryParameter("uri"));
                    }
                    if ("/art".equals(uri.getPath())) return soundcloudArt(uri.getQueryParameter("id"));
                    if ("/local-art".equals(uri.getPath())) return localArt(uri.getQueryParameter("key"));
                    if ("/playlist".equals(uri.getPath())) return spotifyPlaylist(uri.getQueryParameter("id"));
                    if ("/spotify".equals(uri.getPath())) return spotify(uri.getQueryParameter("id"));
                    if ("/resolve".equals(uri.getPath())) return resolve(uri.getQueryParameter("id"));
                    if ("/listen".equals(uri.getPath())) return listen(uri.getQueryParameter("id"),request);
                }
                return loader.shouldInterceptRequest(uri);
            }
            @Override public void onPageCommitVisible(WebView v, String url) { sendInsets(); }
            @Override public void onPageFinished(WebView v, String url) { sendInsets(); }
            @Override public boolean onRenderProcessGone(WebView v, RenderProcessGoneDetail detail) {
                // Android may stop the page's process to free memory. Open the page again instead of closing
                // the app. Playback runs in its service and playlists come back from storage.
                long now = android.os.SystemClock.elapsedRealtime();
                boolean again = rendererLost > 0 && now - rendererLost < 15000;
                rendererLost = now;
                // A page that fails right after opening would loop.
                if (again) return false;
                if (!isFinishing() && !isDestroyed()) recreate();
                return true;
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
        content.setBackgroundColor(android.graphics.Color.rgb(13, 23, 32));
        if (android.os.Build.VERSION.SDK_INT >= 30) drawBehindBars(content);
        else content.setFitsSystemWindows(true);
        content.addView(view);
        setContentView(content);
        view.loadUrl("https://appassets.androidplatform.net/assets/index.html");
    }
    /** The backdrop runs under the system bars. The page gets their size and keeps its controls clear of them. */
    @android.annotation.TargetApi(30)
    private void drawBehindBars(android.view.View content) {
        getWindow().setDecorFitsSystemWindows(false);
        getWindow().setStatusBarColor(android.graphics.Color.TRANSPARENT);
        getWindow().setNavigationBarColor(android.graphics.Color.TRANSPARENT);
        getWindow().setNavigationBarContrastEnforced(false);
        android.view.WindowManager.LayoutParams layout = getWindow().getAttributes();
        layout.layoutInDisplayCutoutMode = android.view.WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        getWindow().setAttributes(layout);
        content.setOnApplyWindowInsetsListener((v, all) -> {
            android.graphics.Insets bars = all.getInsets(android.view.WindowInsets.Type.systemBars() | android.view.WindowInsets.Type.displayCutout());
            int keyboard = all.getInsets(android.view.WindowInsets.Type.ime()).bottom;
            // The page shrinks above the keyboard, so its own bottom margin goes away.
            v.setPadding(0, 0, 0, keyboard);
            float density = getResources().getDisplayMetrics().density;
            insets = String.format(java.util.Locale.ROOT, "{top:%.1f,right:%.1f,bottom:%.1f,left:%.1f}", bars.top / density,
                bars.right / density, keyboard > 0 ? 0 : bars.bottom / density, bars.left / density);
            sendInsets();
            return android.view.WindowInsets.CONSUMED;
        });
    }
    private void sendInsets() {
        if (!insets.isEmpty()) view.evaluateJavascript("for(const [side,size] of Object.entries(" + insets + "))"
            + "document.documentElement.style.setProperty('--inset-'+side,size+'px')", null);
    }
    @SuppressWarnings("deprecation")
    private void immersive(boolean on) {
        if (android.os.Build.VERSION.SDK_INT >= 30) {
            android.view.WindowInsetsController bars = getWindow().getInsetsController();
            if (bars == null) return;
            bars.setSystemBarsBehavior(android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            if (on) bars.hide(android.view.WindowInsets.Type.systemBars());
            else bars.show(android.view.WindowInsets.Type.systemBars());
        } else getWindow().getDecorView().setSystemUiVisibility(!on ? 0 : android.view.View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
            | android.view.View.SYSTEM_UI_FLAG_FULLSCREEN | android.view.View.SYSTEM_UI_FLAG_HIDE_NAVIGATION);
    }
    private void keepLibrary(org.json.JSONObject data) {
        long revision = data.optLong("revision");
        String state = data.optString("state");
        String day = new java.text.SimpleDateFormat("yyyyMMdd", java.util.Locale.ROOT).format(new java.util.Date());
        copyWorker.execute(() -> {
            try { libraryCopy.save(revision, state, day); }
            catch (java.io.IOException failure) { android.util.Log.w("LunoraLibrary", "Library copy failed", failure); }
        });
    }
    /** A cover as a few pixels for the backdrop. It shares the decoded picture with the notification. */
    private WebResourceResponse light(Uri uri) {
        try {
            int w = Integer.parseInt(uri.getQueryParameter("w")), h = Integer.parseInt(uri.getQueryParameter("h"));
            if (w < 1 || h < 1 || w * h > 1024) return json("{}");
            android.graphics.Bitmap cover = readArt(uri.getQueryParameter("src"));
            if (cover == null) return json("{}");
            // Two steps average more of the picture than one.
            android.graphics.Bitmap half = android.graphics.Bitmap.createScaledBitmap(cover, w * 4, h * 4, true);
            android.graphics.Bitmap small = android.graphics.Bitmap.createScaledBitmap(half, w, h, true);
            int[] pixels = new int[w * h];
            small.getPixels(pixels, 0, w, 0, 0, w, h);
            if (small != half) small.recycle();
            if (half != cover) half.recycle();
            StringBuilder rgb = new StringBuilder("{\"rgb\":[");
            for (int i = 0; i < pixels.length; i++) {
                if (i > 0) rgb.append(',');
                rgb.append(pixels[i] >> 16 & 255).append(',').append(pixels[i] >> 8 & 255).append(',').append(pixels[i] & 255);
            }
            return json(rgb.append("]}").toString());
        } catch (Exception unavailable) { return json("{}"); }
    }
    private WebResourceResponse resolve(String id) {
        try {
            org.json.JSONObject info = AudioStreams.resolve(this,id);
            if(info.optString("protocol").startsWith("m3u8"))
                return json(new org.json.JSONObject().put("ready",true).put("hls",info.getString("url")).put("image",artwork(info)).toString());
            streams.put(id,info);
            return json(new org.json.JSONObject().put("ready",true).put("image",artwork(info)).toString());
        } catch(Exception e) { return json("{\"ready\":false}"); }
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
            for(java.util.Map.Entry<String,String> header:request.getRequestHeaders().entrySet())
                if("Range".equalsIgnoreCase(header.getKey()))conn.setRequestProperty("Range",header.getValue());
            int code=conn.getResponseCode();
            if(code==401 || code==403 || code==410)AudioStreams.invalidate(id,info);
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
                    .put("name",t.getString("title")).put("artist",t.optString("subtitle"))
                    .put("durationMs",Math.max(0,t.optLong("duration",0))));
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
    private WebResourceResponse catalogResponse(Uri uri) {
        try {
            switch (uri.getPath()) {
                case "/catalog": return json(TrackCatalog.search(this, uri.getQueryParameter("q")).toString());
                case "/legacy-duration": return json(new org.json.JSONObject()
                    .put("durationMs", TrackCatalog.legacyDuration(this, uri.getQueryParameter("id"))).toString());
                default:
                    String mode="tracks";
                    if ("/related".equals(uri.getPath())) mode="1".equals(uri.getQueryParameter("profile")) ? "discovery" : "related";
                    return json(TrackCatalog.batch(this,mode,uri.getQueryParameter("ids")).toString());
            }
        } catch (Exception error) { return json("{\"unavailable\":true}"); }
    }

    private WebResourceResponse savedLocalInfo(String value) {
        if (value == null || value.length() > 4096) return json("{}");
        Uri uri = Uri.parse(value);
        if (!"content".equals(uri.getScheme())) return json("{}");
        for (android.content.UriPermission permission : getContentResolver().getPersistedUriPermissions())
            if (permission.isReadPermission() && uri.equals(permission.getUri())) return readLocal(uri, false);
        return json("{}");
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
    static String artwork(org.json.JSONObject item){
        String url=item.optString("thumbnail","");
        if(url.startsWith("https://")) return coverUrl(url);
        org.json.JSONArray images=item.optJSONArray("thumbnails");
        for(int i=images==null?-1:images.length()-1;i>=0;i--){
            org.json.JSONObject img=images.optJSONObject(i);
            if(img!=null && img.optString("url").startsWith("https://"))return coverUrl(img.optString("url"));
        }
        return "";
    }

    static String coverUrl(String src){
        if(!src.startsWith("https://"))return src;
        String host=Uri.parse(src).getHost();
        if(host==null || !host.endsWith(".sndcdn.com"))return src;
        return src.replaceFirst("-(original|t[0-9]+x[0-9]+|large|crop)\\.(jpg|jpeg|png)(?=[?#]|$)","-t300x300.jpg");
    }

    private WebResourceResponse localArt(String key){
        Uri uri=selectedFile;
        if(uri==null || key==null || !key.equals(selectedArtKey))return json("{}");
        return readLocal(uri, true);
    }
    private WebResourceResponse readLocal(Uri uri, boolean includeArt) {
        org.json.JSONObject info = new org.json.JSONObject();
        android.media.MediaMetadataRetriever tags=new android.media.MediaMetadataRetriever();
        try{
            tags.setDataSource(this,uri);
            info.put("durationMs",Long.parseLong(java.util.Objects.toString(
                tags.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION),"0")));
            info.put("name",tags.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_TITLE));
            info.put("artist",tags.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_ARTIST));
            info.put("genre",tags.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_GENRE));
            if (!includeArt) return json(info.toString());
            byte[] raw=tags.getEmbeddedPicture();
            if(raw==null)return json(info.toString());
            android.graphics.BitmapFactory.Options opt=new android.graphics.BitmapFactory.Options();
            opt.inJustDecodeBounds=true;
            android.graphics.BitmapFactory.decodeByteArray(raw,0,raw.length,opt);
            opt.inJustDecodeBounds=false;opt.inSampleSize=1;
            while(Math.max(opt.outWidth,opt.outHeight)/opt.inSampleSize>384)opt.inSampleSize*=2;
            android.graphics.Bitmap bmp=android.graphics.BitmapFactory.decodeByteArray(raw,0,raw.length,opt);
            if(bmp==null)return json(info.toString());
            java.io.ByteArrayOutputStream bytes=new java.io.ByteArrayOutputStream();
            bmp.compress(android.graphics.Bitmap.CompressFormat.JPEG,75,bytes);bmp.recycle();
            return json(info.put("image","data:image/jpeg;base64,"+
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
            new android.app.NotificationChannel("playback",getString(R.string.playback),android.app.NotificationManager.IMPORTANCE_LOW));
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
                        if("webListening".equals(data.optString("command"))) {
                            ListeningStats stats=ListeningStats.get(this);
                            if(data.optBoolean("playing"))stats.playing(this,data.optJSONObject("track"));
                            else stats.stopped(this);
                            return;
                        }
                        if("keep".equals(data.optString("command"))) { keepLibrary(data); return; }
                        if("immersive".equals(data.optString("command"))) { immersive(data.optBoolean("on")); return; }
                        // The page may not navigate on its own, so it asks for this after a change of language.
                        if("reload".equals(data.optString("command"))) { view.reload(); return; }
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
    private static final android.util.LruCache<String,android.graphics.Bitmap> covers=new android.util.LruCache<String,android.graphics.Bitmap>(2*1024*1024){
        @Override protected int sizeOf(String key,android.graphics.Bitmap image){return image.getByteCount();}
    };
    static android.graphics.Bitmap readArt(String src) throws Exception {
        src=coverUrl(src);
        byte[] bytes;
        if(src.startsWith("data:image/")){
            int comma=src.indexOf(',');
            if(comma<0 || src.length()>800000)return null;
            bytes=android.util.Base64.decode(src.substring(comma+1),android.util.Base64.DEFAULT);
        } else {
            android.graphics.Bitmap cached=covers.get(src);
            if(cached!=null)return cached;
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
        android.graphics.Bitmap bitmap=android.graphics.BitmapFactory.decodeByteArray(bytes,0,bytes.length,options);
        if(bitmap!=null && src.startsWith("https://"))covers.put(src,bitmap);
        return bitmap;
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
        view.evaluateJavascript("typeof goBack==='function' && goBack()", value->{
            if(!"true".equals(value))super.onBackPressed();
        });
    }
    @Override protected void onDestroy(){
        ListeningStats.get(this).stopped(this);
        if(nativePlayer!=null)nativePlayer.listener=null;
        unbindService(connection);
        artworkWorker.shutdownNow();
        // Queued library copies still finish.
        copyWorker.shutdown();
        if(session!=null){session.release();notifications.cancel(19);}
        // A detached WebView keeps its renderer memory until it is destroyed.
        ((android.view.ViewGroup)view.getParent()).removeView(view);
        view.destroy();
        super.onDestroy();
    }
    @Override public void onTrimMemory(int level){
        super.onTrimMemory(level);
        if(level>=TRIM_MEMORY_UI_HIDDEN)covers.evictAll();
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

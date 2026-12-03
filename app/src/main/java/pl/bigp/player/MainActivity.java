package pl.bigp.player;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.webkit.*;
import androidx.webkit.WebViewAssetLoader;

public class MainActivity extends Activity {
    private final java.util.Map<String,org.json.JSONObject> streams = new java.util.concurrent.ConcurrentHashMap<>();
    private ValueCallback<Uri[]> selection;
    private WebView view;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        getSharedPreferences("spotify", MODE_PRIVATE).edit().clear().apply();
        WebViewAssetLoader loader = new WebViewAssetLoader.Builder()
            .addPathHandler("/assets/", new WebViewAssetLoader.AssetsPathHandler(this)).build();
        view = new WebView(this);
        view.getSettings().setJavaScriptEnabled(true);
        view.getSettings().setDomStorageEnabled(true);
        view.getSettings().setAllowFileAccess(false);
        view.setWebViewClient(new WebViewClient() {
            @Override public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest request) {
                Uri uri = request.getUrl();
                if ("https".equals(uri.getScheme()) && "appassets.androidplatform.net".equals(uri.getHost())
                        && "/catalog".equals(uri.getPath())) return searchMusic(uri.getQueryParameter("q"));
                if ("https".equals(uri.getScheme()) && "appassets.androidplatform.net".equals(uri.getHost())) {
                    if ("/spotify".equals(uri.getPath())) return spotify(uri.getQueryParameter("id"));
                    if ("/resolve".equals(uri.getPath())) return resolve(uri.getQueryParameter("id"));
                    if ("/listen".equals(uri.getPath())) return listen(uri.getQueryParameter("id"),request);
                }
                return loader.shouldInterceptRequest(uri);
            }
            @Override public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest request) {
                if (!request.isForMainFrame()) return false;
                Uri target = request.getUrl();
                if ("https".equals(target.getScheme()) && "www.youtube.com".equals(target.getHost())) {
                    try { startActivity(new Intent(Intent.ACTION_VIEW,target)); }
                    catch (android.content.ActivityNotFoundException ignored) { }
                }
                return true;
            }
            @Override public boolean shouldOverrideUrlLoading(WebView v, String url) {
                Uri target = Uri.parse(url);
                if ("https".equals(target.getScheme()) && "www.youtube.com".equals(target.getHost())) {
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
        setContentView(view);
        view.loadUrl("https://appassets.androidplatform.net/assets/index.html");
    }
    private WebResourceResponse resolve(String id) {
        try {
            boolean sc = id != null && id.matches("sc:[0-9]{1,16}");
            if (!sc && (id == null || !id.matches("[A-Za-z0-9_-]{11}"))) throw new IllegalArgumentException();
            com.yausername.youtubedl_android.YoutubeDL engine = com.yausername.youtubedl_android.YoutubeDL.getInstance();
            engine.init(getApplicationContext());
            com.yausername.youtubedl_android.YoutubeDLRequest command =
                new com.yausername.youtubedl_android.YoutubeDLRequest(sc ? "https://api.soundcloud.com/tracks/"+id.substring(3) : "https://www.youtube.com/watch?v="+id);
            command.addOption("-f",sc ? "bestaudio[protocol=https]/best[protocol=https]/bestaudio/best" : "bestaudio[protocol=https]");
            command.addOption("--no-playlist"); command.addOption("--dump-single-json");
            org.json.JSONObject info = new org.json.JSONObject(engine.execute(command).getOut());
            if (!info.getString("url").startsWith("https://")) throw new java.io.IOException();
            if(sc && info.optString("protocol").startsWith("m3u8"))
                return json(new org.json.JSONObject().put("ready",true).put("hls",info.getString("url")).toString());
            streams.put(id,info);
            return json("{\"ready\":true}");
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
                    .put("image",song.optString("thumbnail","")));
            }
            return json(result.toString());
        } catch(Exception error){return json("{\"unavailable\":true}");}
    }
    private WebResourceResponse json(String value) {
        return new WebResourceResponse("application/json", "UTF-8",
                new java.io.ByteArrayInputStream(value.getBytes(java.nio.charset.StandardCharsets.UTF_8)));
    }
    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == 1 && selection != null) {
            selection.onReceiveValue(result == RESULT_OK && data != null && data.getData() != null
                ? new Uri[]{data.getData()} : null);
            selection = null;
        }
    }
}

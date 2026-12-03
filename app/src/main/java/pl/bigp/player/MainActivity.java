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
                        && "/catalog".equals(uri.getPath())) return searchVideos(uri.getQueryParameter("q"));
                if ("https".equals(uri.getScheme()) && "appassets.androidplatform.net".equals(uri.getHost())) {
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
            if (id == null || !id.matches("[A-Za-z0-9_-]{11}")) throw new IllegalArgumentException();
            com.yausername.youtubedl_android.YoutubeDL engine = com.yausername.youtubedl_android.YoutubeDL.getInstance();
            engine.init(getApplicationContext());
            com.yausername.youtubedl_android.YoutubeDLRequest command =
                new com.yausername.youtubedl_android.YoutubeDLRequest("https://www.youtube.com/watch?v="+id);
            command.addOption("-f","bestaudio[protocol=https]");
            command.addOption("--no-playlist"); command.addOption("--dump-single-json");
            org.json.JSONObject info = new org.json.JSONObject(engine.execute(command).getOut());
            if (!info.getString("url").startsWith("https://")) throw new java.io.IOException();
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
    private WebResourceResponse searchVideos(String query) {
        java.net.HttpURLConnection connection = null;
        try {
            if (query == null || query.length() > 200) throw new java.io.IOException();
            String url = "https://www.youtube.com/results?hl=en&search_query=" +
                    java.net.URLEncoder.encode(query, "UTF-8");
            connection = (java.net.HttpURLConnection)new java.net.URL(url).openConnection();
            connection.setRequestProperty("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36");
            connection.setConnectTimeout(8000);
            connection.setReadTimeout(10000);
            StringBuilder page = new StringBuilder();
            try (java.io.Reader reader = new java.io.InputStreamReader(connection.getInputStream(), "UTF-8")) {
                char[] buffer = new char[8192];
                int n;
                while ((n = reader.read(buffer)) != -1 && page.length() < 5000000) page.append(buffer, 0, n);
            }
            String marker = "var ytInitialData = ";
            int start = page.indexOf(marker);
            if (start < 0) throw new java.io.IOException();
            Object data = new org.json.JSONTokener(page.substring(start + marker.length())).nextValue();
            org.json.JSONArray songs = new org.json.JSONArray();
            collectVideos(data, songs);
            return json(songs.toString());
        } catch (Exception e) {
            return json("{\"unavailable\":true}");
        } finally { if (connection != null) connection.disconnect(); }
    }
    private WebResourceResponse json(String value) {
        return new WebResourceResponse("application/json", "UTF-8",
                new java.io.ByteArrayInputStream(value.getBytes(java.nio.charset.StandardCharsets.UTF_8)));
    }
    private void collectVideos(Object value, org.json.JSONArray songs) throws org.json.JSONException {
        if (songs.length() >= 20) return;
        if (value instanceof org.json.JSONObject) {
            org.json.JSONObject object = (org.json.JSONObject)value;
            org.json.JSONObject video = object.optJSONObject("videoRenderer");
            if (video != null) {
                String id = video.optString("videoId");
                if (id.matches("[A-Za-z0-9_-]{11}")) songs.put(new org.json.JSONObject()
                    .put("video", id).put("name", firstRun(video, "title")).put("artist", firstRun(video,"ownerText")));
                return;
            }
            java.util.Iterator<String> keys = object.keys();
            while(keys.hasNext()) collectVideos(object.opt(keys.next()), songs);
        } else if (value instanceof org.json.JSONArray) {
            org.json.JSONArray array = (org.json.JSONArray)value;
            for(int i=0;i<array.length();i++) collectVideos(array.opt(i), songs);
        }
    }
    private String firstRun(org.json.JSONObject obj, String key) {
        org.json.JSONObject field = obj.optJSONObject(key);
        if(field == null) return "";
        org.json.JSONArray runs = field.optJSONArray("runs");
        return runs == null || runs.optJSONObject(0) == null ? field.optString("simpleText") : runs.optJSONObject(0).optString("text");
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

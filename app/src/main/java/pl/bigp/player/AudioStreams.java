package pl.bigp.player;

import android.content.Context;
import android.os.SystemClock;
import android.util.LruCache;
import com.yausername.youtubedl_android.YoutubeDL;
import com.yausername.youtubedl_android.YoutubeDLRequest;
import java.io.File;
import java.io.IOException;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.FutureTask;
import org.json.JSONObject;

final class AudioStreams {
    private static final long LIFETIME_MS = 4 * 60_000L;
    private static final LruCache<String, JSONObject> recent = new LruCache<>(12);
    private static final Map<String, FutureTask<JSONObject>> pending = new HashMap<>();

    // Both the native player and the WebView can ask for the same signed address.
    static JSONObject resolve(Context context, String id) throws Exception {
        boolean soundCloud = id != null && id.matches("sc:[0-9]{1,16}");
        if (!soundCloud && (id == null || !id.matches("[A-Za-z0-9_-]{11}"))) {
            throw new IllegalArgumentException("Invalid track ID");
        }
        FutureTask<JSONObject> task;
        boolean owner;
        synchronized (pending) {
            JSONObject hit = recent.get(id);
            if (isFresh(hit)) return hit;
            task = pending.get(id);
            owner = task == null;
            if (owner) {
                task = new FutureTask<>(() -> {
                    JSONObject info = extract(context.getApplicationContext(), id, soundCloud);
                    synchronized (pending) { recent.put(id, info); }
                    return info;
                });
                pending.put(id, task);
            }
        }
        try {
            if (owner) task.run();
            return task.get();
        } finally {
            if (owner) synchronized (pending) { pending.remove(id); }
        }
    }

    static boolean isFresh(JSONObject info) {
        return info != null && SystemClock.elapsedRealtime() < info.optLong("validUntil");
    }

    static void invalidate(String id, JSONObject info) {
        synchronized (pending) {
            if (info != null && recent.get(id) == info) recent.remove(id);
        }
    }

    static void configureCache(Context context, YoutubeDLRequest request) {
        // The Android wrapper disables yt-dlp's cache unless a writable directory is supplied.
        request.addOption("--cache-dir", new File(context.getCacheDir(), "music-catalog").getAbsolutePath());
    }

    static void configureFormat(YoutubeDLRequest request, boolean soundCloud) {
        String audio = "bestaudio[format_id!=download][ext~='^(m4a|aac|mp3|opus|webm|ogg|mp4)$']";
        // SoundCloud's HLS Opus segments are Ogg. Media3's HLS extractor handles AAC and MP3.
        audio += soundCloud ? "[format_id!^=hls_opus]" : "[protocol=https]";
        request.addOption("-f", audio + "[format_id!*=preview]/" + audio);
        // Pick the highest advertised rate up to 96 kb/s, or the lowest above it.
        request.addOption("-S", "abr:96,tbr:96,+size,proto");
        request.addOption("--format-sort-force");
        request.addOption("--simulate");
        request.addOption("--no-playlist");
        request.addOption("--dump-single-json");
    }

    private static JSONObject extract(Context context, String id, boolean soundCloud) throws Exception {
        YoutubeDL engine = YoutubeDL.getInstance();
        engine.init(context);
        String url = soundCloud ? "https://api.soundcloud.com/tracks/" + id.substring(3)
                                : "https://www.youtube.com/watch?v=" + id;
        YoutubeDLRequest request = new YoutubeDLRequest(url);
        configureCache(context, request);
        configureFormat(request, soundCloud);
        JSONObject info = new JSONObject(engine.execute(request).getOut());
        String stream = info.getString("url");
        if (!stream.startsWith("https://")) throw new IOException("Missing HTTPS audio stream");
        return new JSONObject().put("url", stream).put("http_headers", info.optJSONObject("http_headers"))
                .put("protocol", info.optString("protocol")).put("thumbnail", MainActivity.artwork(info))
                .put("validUntil", SystemClock.elapsedRealtime() + LIFETIME_MS);
    }
}

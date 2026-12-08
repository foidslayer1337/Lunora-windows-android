package pl.bigp.player;

import android.content.Context;
import com.yausername.youtubedl_android.YoutubeDL;
import com.yausername.youtubedl_android.YoutubeDLRequest;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import org.json.JSONArray;
import org.json.JSONObject;

final class TrackCatalog {
    private static File pluginDir;

    private static synchronized File plugin(Context context) throws IOException {
        if (pluginDir != null) return pluginDir;
        File root = new File(context.getCacheDir(), "catalog-plugin-v2");
        File dir = new File(root, "lunora/yt_dlp_plugins/extractor");
        if (!dir.isDirectory() && !dir.mkdirs()) throw new IOException("Catalog directory unavailable");
        File dest = new File(dir, "lunora_catalog.py");
        try (InputStream source = context.getAssets().open("catalog/lunora_catalog.py");
             FileOutputStream out = new FileOutputStream(dest)) {
            byte[] buf = new byte[4096];
            int n;
            while ((n = source.read(buf)) != -1) out.write(buf, 0, n);
        }
        return pluginDir = root;
    }

    private static synchronized JSONArray entries(Context context, String input, boolean usePlugin) throws Exception {
        YoutubeDL engine = YoutubeDL.getInstance();
        engine.init(context.getApplicationContext());
        YoutubeDLRequest request = new YoutubeDLRequest(input);
        AudioStreams.configureCache(context, request);
        if (usePlugin) request.addOption("--plugin-dirs", plugin(context).getAbsolutePath());
        request.addOption("--flat-playlist");
        request.addOption("--simulate");
        request.addOption("--dump-single-json");
        request.addOption("--socket-timeout", "8");
        request.addOption("--extractor-retries", "0");
        return new JSONObject(engine.execute(request).getOut()).getJSONArray("entries");
    }

    static JSONArray songs(JSONArray entries) throws Exception {
        JSONArray out = new JSONArray();
        for (int i = 0; i < entries.length(); i++) {
            JSONObject raw = entries.optJSONObject(i);
            if (raw == null || !raw.optString("id").matches("[0-9]{1,16}")) continue;
            JSONObject song = new JSONObject().put("soundcloud", "sc:" + raw.getString("id"))
                .put("name", raw.optString("title")).put("artist", raw.optString("uploader", "SoundCloud"))
                .put("image", MainActivity.artwork(raw));
            if (!raw.isNull("lunora_genre")) song.put("genre", raw.getString("lunora_genre"));
            if (raw.optJSONArray("lunora_tags") != null) song.put("tags", raw.getJSONArray("lunora_tags"));
            double bpm = raw.optDouble("lunora_bpm", 0);
            if (bpm >= 35 && bpm <= 300) song.put("bpm", bpm);
            String wave = raw.optString("lunora_wave", "");
            if (Waveform.accepts(wave)) song.put("waveform", wave);
            long ms = Math.round(raw.optDouble("duration", 0) * 1000);
            if (ms > 0) song.put("durationMs", ms);
            if (raw.optString("lunora_seed").matches("[0-9]{1,16}"))
                song.put("seed", "sc:" + raw.getString("lunora_seed"));
            out.put(song);
        }
        return out;
    }

    static JSONArray search(Context context, String query) throws Exception {
        if (query == null || query.trim().isEmpty() || query.length() > 200) return new JSONArray();
        return songs(entries(context, "lunora:search:" + android.net.Uri.encode(query.trim()), true));
    }

    static JSONArray batch(Context context, String mode, String ids) throws Exception {
        int limit = "tracks".equals(mode) ? 16 : 3;
        if (ids == null || ids.length() > 272 || !ids.matches("[0-9]{1,16}(,[0-9]{1,16})*")
                || ids.split(",").length > limit) return new JSONArray();
        return songs(entries(context, "lunora:" + mode + ":" + ids, true));
    }

    static long legacyDuration(Context context, String id) throws Exception {
        if (id == null || !id.matches("[A-Za-z0-9_-]{11}")) return 0;
        JSONObject hit = entries(context, "ytsearch1:" + id, false).optJSONObject(0);
        return hit != null && id.equals(hit.optString("id")) ? Math.round(hit.optDouble("duration", 0) * 1000) : 0;
    }
}

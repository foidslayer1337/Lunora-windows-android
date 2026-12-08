package pl.bigp.player;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

final class Waveform {
    // SoundCloud serves a small JSON amplitude envelope separately from the audio.
    static boolean accepts(String url) {
        return url != null && url.length() <= 220
            && url.matches("https://wave\\.sndcdn\\.com/[A-Za-z0-9_-]+\\.json");
    }

    static JSONArray read(String url) {
        if (!accepts(url)) return new JSONArray();
        HttpURLConnection conn = null;
        try {
            conn = (HttpURLConnection) new URL(url).openConnection();
            conn.setInstanceFollowRedirects(false);
            conn.setConnectTimeout(2200);
            conn.setReadTimeout(2200);
            if (conn.getResponseCode() != 200 || conn.getContentLength() > 16384) return new JSONArray();
            try (InputStream input = conn.getInputStream(); ByteArrayOutputStream out = new ByteArrayOutputStream()) {
                byte[] chunk = new byte[1024];
                int n;
                while ((n = input.read(chunk)) != -1) {
                    if (out.size() + n > 16384) return new JSONArray();
                    out.write(chunk, 0, n);
                }
                return describe(new JSONObject(out.toString(StandardCharsets.UTF_8.name())).optJSONArray("samples"));
            }
        } catch (Exception ignored) { return new JSONArray(); }
        finally { if (conn != null) conn.disconnect(); }
    }

    static JSONArray describe(JSONArray samples) throws JSONException {
        if (samples == null || samples.length() < 12 || samples.length() > 4096) return new JSONArray();
        int n = samples.length();
        double[] levels = new double[n];
        for (int i = 0; i < n; i++) {
            levels[i] = samples.optDouble(i, -1);
            if (!(levels[i] >= 0 && levels[i] <= 65535)) return new JSONArray();
        }
        double[] ordered = levels.clone();
        Arrays.sort(ordered);
        double peak = ordered[(n-1)*95/100];
        if (peak <= 0) return new JSONArray();
        double mean = 0, change = 0, quiet = 0, previous = 0;
        for (int i = 0; i < n; i++) {
            double level = Math.min(1, levels[i] / peak);
            mean += level;
            if (i > 0) change += Math.abs(level - previous);
            if (level < 0.4) quiet++;
            previous = level;
        }
        return new JSONArray().put(mean/n).put(quiet/n).put(change/(n-1));
    }
}

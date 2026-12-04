package pl.bigp.player;

import android.content.Context;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import com.yausername.youtubedl_android.YoutubeDL;
import com.yausername.youtubedl_android.YoutubeDLRequest;
import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.assertEquals;

@RunWith(AndroidJUnit4.class)
public class AudioStreamsTest {
    private JSONObject format(String id, String ext, String video, int kbps) throws Exception {
        return new JSONObject().put("format_id", id).put("ext", ext).put("vcodec", video)
                .put("acodec", "mp4a.40.2").put("abr", kbps)
                .put("url", "https://example.invalid/" + id + "." + ext);
    }

    private String selected(JSONObject... formats) throws Exception {
        Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
        JSONArray options = new JSONArray();
        for (JSONObject format : formats) options.put(format);
        JSONObject fixture = new JSONObject().put("id", "fixture").put("title", "Test")
                .put("extractor", "soundcloud").put("extractor_key", "Soundcloud").put("formats", options);
        File file = File.createTempFile("audio-formats", ".json", context.getCacheDir());
        try {
            try (FileOutputStream stream = new FileOutputStream(file)) {
                stream.write(fixture.toString().getBytes(StandardCharsets.UTF_8));
            }
            YoutubeDL engine = YoutubeDL.getInstance();
            engine.init(context);
            YoutubeDLRequest request = new YoutubeDLRequest(Collections.<String>emptyList());
            AudioStreams.configureCache(context, request);
            AudioStreams.configureFormat(request, true);
            request.addOption("--no-check-formats");
            request.addOption("--load-info-json", file.getAbsolutePath());
            return new JSONObject(engine.execute(request).getOut()).getString("format_id");
        } finally {
            file.delete();
        }
    }

    @Test public void choosesFullCompressedAudioNear96Kbps() throws Exception {
        assertEquals("aac96", selected(format("video", "mp4", "h264", 96),
                format("download", "mp3", "none", 96), format("lossless", "wav", "none", 96),
                format("aac96", "m4a", "none", 96), format("mp3", "mp3", "none", 128),
                format("opus64", "opus", "none", 64)));
    }

    @Test public void choosesLowestFullStreamAboveTargetBeforeAPreview() throws Exception {
        assertEquals("mp3128", selected(format("aac96_preview", "m4a", "none", 96),
                format("mp3128", "mp3", "none", 128), format("aac160", "m4a", "none", 160)));
    }

    @Test public void limitsExistingSoundCloudCoverUrlsAndKeepsLocalArt() {
        assertEquals("https://i1.sndcdn.com/artworks-123-t300x300.jpg?v=2",
                MainActivity.coverUrl("https://i1.sndcdn.com/artworks-123-original.png?v=2"));
        assertEquals("content://media/1", MainActivity.coverUrl("content://media/1"));
    }
}

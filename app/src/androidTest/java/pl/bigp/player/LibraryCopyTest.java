package pl.bigp.player;

import android.content.Context;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public class LibraryCopyTest {
    private final Context context = InstrumentationRegistry.getInstrumentation().getTargetContext();
    private final File folder = new File(context.getCacheDir(), "library-" + UUID.randomUUID());
    private final LibraryCopy copy = new LibraryCopy(folder);

    private static String state(String name) { return "{\"playlists\":[{\"name\":\"" + name + "\",\"tracks\":[]}]}"; }
    private String name() throws Exception {
        return new JSONObject(copy.read()).getJSONObject("state").getJSONArray("playlists").getJSONObject(0).getString("name");
    }
    private void damage(String file, String text) throws Exception {
        try (FileOutputStream out = new FileOutputStream(new File(folder, file))) { out.write(text.getBytes(StandardCharsets.UTF_8)); }
    }
    @After public void clean() {
        File[] files = folder.listFiles();
        if (files != null) for (File file : files) file.delete();
        folder.delete();
    }

    @Test public void survivesDamageAndKeepsFiveDays() throws Exception {
        assertEquals("{}", copy.read());
        copy.save(1, state("Zażółć"), "20260101");
        assertEquals("Zażółć", name());
        assertEquals(1, new JSONObject(copy.read()).getLong("revision"));
        // The first change of a day keeps the state from before it.
        copy.save(2, state("Druga"), "20260102");
        copy.save(3, state("Trzecia"), "20260102");
        assertEquals("Trzecia", name());
        for (String broken : new String[]{"", "{\"revision\":4,\"state\":{\"play", "[]", "{\"state\":{\"playlists\":null}}"}) {
            damage("library.json", broken);
            assertEquals("Zażółć", name());
        }
        // A damaged file never replaces a good copy.
        copy.save(5, state("Piąta"), "20260103");
        assertFalse(new File(folder, "library-20260103.json").exists());
        for (int day = 10; day < 20; day++) copy.save(day, state("Dzień " + day), "202601" + day);
        assertEquals(6, folder.list().length);
        assertTrue(new File(folder, "library.json").delete());
        assertEquals("Dzień 18", name());
    }
}

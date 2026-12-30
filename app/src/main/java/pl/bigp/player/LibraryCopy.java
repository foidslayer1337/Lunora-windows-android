package pl.bigp.player;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Playlists, equalizer and appearance outside web storage. The page sends its state after every change.
 * The newest state replaces library.json and the first change of a day keeps the state from before it.
 */
final class LibraryCopy {
    private static final int DAYS = 5;
    private final File folder;

    LibraryCopy(File folder) { this.folder = folder; }

    /** @param day eight digits, for example 20261230 */
    synchronized void save(long revision, String state, String day) throws IOException {
        if (!folder.isDirectory() && !folder.mkdirs()) throw new IOException("No folder for the library copy");
        File newest = new File(folder, "library.json"), copy = new File(folder, "library-" + day + ".json");
        if (newest.isFile() && !copy.exists() && read(newest) != null) {
            write(copy, bytes(newest));
            String[] days = days();
            for (int i = DAYS; i < days.length; i++) new File(folder, days[i]).delete();
        }
        write(newest, ("{\"revision\":" + revision + ",\"state\":" + state + "}").getBytes(StandardCharsets.UTF_8));
    }

    /** The newest readable state, or an empty object. */
    synchronized String read() {
        String found = read(new File(folder, "library.json"));
        for (String day : days()) {
            if (found != null) break;
            found = read(new File(folder, day));
        }
        return found == null ? "{}" : found;
    }

    private String[] days() {
        String[] names = folder.list((dir, name) -> name.matches("library-\\d{8}\\.json"));
        if (names == null) return new String[0];
        Arrays.sort(names, Collections.reverseOrder());
        return names;
    }

    private static String read(File file) {
        if (!file.isFile()) return null;
        try {
            String text = new String(bytes(file), StandardCharsets.UTF_8);
            new JSONObject(text).getJSONObject("state").getJSONArray("playlists");
            return text;
        } catch (IOException | JSONException damaged) { return null; }
    }

    private static byte[] bytes(File file) throws IOException {
        try (InputStream in = new FileInputStream(file)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream((int) file.length() + 1);
            byte[] buffer = new byte[16384];
            for (int n; (n = in.read(buffer)) != -1; ) out.write(buffer, 0, n);
            return out.toByteArray();
        }
    }

    private static void write(File file, byte[] data) throws IOException {
        File fresh = new File(file.getPath() + ".new");
        try (FileOutputStream out = new FileOutputStream(fresh)) {
            out.write(data);
            // The bytes must be on the disk before the old file goes away.
            out.getFD().sync();
        }
        if (!fresh.renameTo(file)) throw new IOException("Library copy was not replaced");
    }
}

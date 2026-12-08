package pl.bigp.player;

import android.content.Context;
import android.database.Cursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteOpenHelper;
import android.os.SystemClock;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import java.util.function.LongSupplier;
import org.json.JSONObject;

/** One audible source at a time, including when a service outlives the activity. */
final class ListeningStats extends SQLiteOpenHelper {
    private static ListeningStats instance;
    static synchronized ListeningStats get(Context ctx) {
        if (instance == null) instance = new ListeningStats(ctx.getApplicationContext(), "listening.db", SystemClock::elapsedRealtime);
        return instance;
    }

    private final ScheduledThreadPoolExecutor worker = new ScheduledThreadPoolExecutor(1);
    private final LongSupplier clock;
    // Access to the session and database is serialized on worker.
    private Object owner;
    private String current;
    private long since;
    private ScheduledFuture<?> timer;

    ListeningStats(Context context, String dbName, LongSupplier clock) {
        super(context, dbName, null, 1);
        this.clock = clock;
        worker.setRemoveOnCancelPolicy(true);
    }

    @Override public void onCreate(SQLiteDatabase db) {
        db.execSQL("CREATE TABLE listens(id TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL, listened INTEGER NOT NULL DEFAULT 0)");
    }
    @Override public void onUpgrade(SQLiteDatabase db, int oldVersion, int newVersion) {}

    static String identity(JSONObject song) {
        for (String field : new String[]{"soundcloud", "video", "fileKey", "documentUri", "src"}) {
            String id = song.optString(field);
            if (!song.isNull(field) && !id.isEmpty() && !id.startsWith("blob:")) return field + ":" + id;
        }
        return "track:" + song.optString("artist") + "\n" + song.optString("name");
    }

    void playing(Object source, JSONObject song) {
        if (song == null) { stopped(source); return; }
        String id = identity(song), title = song.optString("name"), artist = song.optString("artist");
        long now = clock.getAsLong();
        worker.execute(() -> {
            if (owner == source && id.equals(current)) return;
            checkpoint(now);
            SQLiteDatabase db = getWritableDatabase();
            db.execSQL("INSERT OR IGNORE INTO listens(id,title,artist) VALUES(?,?,?)", new Object[]{id,title,artist});
            db.execSQL("UPDATE listens SET title=?, artist=? WHERE id=?", new Object[]{title,artist,id});
            owner = source;
            current = id;
            since = now;
            if (timer == null) timer = worker.scheduleWithFixedDelay(() -> checkpoint(clock.getAsLong()), 10, 10, TimeUnit.SECONDS);
        });
    }

    void stopped(Object source) {
        long now = clock.getAsLong();
        worker.execute(() -> {
            if (owner != source) return;
            checkpoint(now);
            owner = null;
            current = null;
            if (timer != null) { timer.cancel(false); timer = null; }
        });
    }

    private void checkpoint(long now) {
        if (current != null && now > since) {
            getWritableDatabase().execSQL("UPDATE listens SET listened=listened+? WHERE id=?", new Object[]{now-since,current});
            since = now;
        }
    }

    JSONObject snapshot() {
        try {
            return worker.submit(() -> {
                long pending = current == null ? 0 : Math.max(0, clock.getAsLong()-since);
                SQLiteDatabase db = getReadableDatabase();
                JSONObject result = new JSONObject();
                try (Cursor c = db.rawQuery("SELECT COALESCE(SUM(listened),0) FROM listens", null)) {
                    c.moveToFirst();
                    result.put("totalMs", c.getLong(0) + pending);
                }
                String query = "SELECT title,artist,listened + CASE WHEN id=? THEN CAST(? AS INTEGER) ELSE 0 END AS total FROM listens ORDER BY total DESC,id LIMIT 1";
                try (Cursor c = db.rawQuery(query, new String[]{current == null ? "" : current, Long.toString(pending)})) {
                    if (c.moveToFirst() && c.getLong(2)>0)
                        result.put("favorite", new JSONObject().put("name",c.getString(0)).put("artist",c.getString(1)).put("ms",c.getLong(2)));
                }
                return result;
            }).get();
        } catch (InterruptedException e) { Thread.currentThread().interrupt(); return new JSONObject(); }
        catch (java.util.concurrent.ExecutionException e) { return new JSONObject(); }
    }

    @Override public void close() {
        worker.shutdownNow();
        super.close();
    }
}

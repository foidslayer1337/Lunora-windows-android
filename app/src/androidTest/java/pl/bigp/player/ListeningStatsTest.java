package pl.bigp.player;

import android.content.Context;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.util.concurrent.atomic.AtomicLong;
import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public class ListeningStatsTest {
    @Test public void totalsOnlyAudibleIntervalsAndPersistsFavoriteAcrossRestarts() throws Exception {
        Context context=InstrumentationRegistry.getInstrumentation().getTargetContext();
        String name="stats-test-"+System.nanoTime()+".db";
        AtomicLong clock=new AtomicLong(1000);
        Object service=new Object(), web=new Object();
        JSONObject first=new JSONObject().put("soundcloud","sc:1").put("name","First");
        JSONObject second=new JSONObject().put("fileKey","2").put("name","Second").put("artist","Local");
        ListeningStats stats=new ListeningStats(context,name,clock::get);
        try {
            assertEquals(0,stats.snapshot().getLong("totalMs"));
            stats.playing(service,first);
            clock.addAndGet(4000);
            stats.playing(service,first);
            clock.addAndGet(2000);
            stats.stopped(service);
            clock.addAndGet(60000); // paused or buffering
            stats.playing(web,second);
            clock.addAndGet(9000);
            stats.stopped(service); // late callback after handover
            JSONObject live=stats.snapshot();
            assertEquals(15000,live.getLong("totalMs"));
            assertEquals("Second",live.getJSONObject("favorite").getString("name"));
            stats.stopped(web);
            assertEquals(9000,stats.snapshot().getJSONObject("favorite").getLong("ms"));
            stats.close();
            stats=new ListeningStats(context,name,clock::get);
            assertEquals(15000,stats.snapshot().getLong("totalMs"));
            assertEquals("Local",stats.snapshot().getJSONObject("favorite").getString("artist"));
        } finally {stats.close();context.deleteDatabase(name);}
    }

    @Test public void envelopesDescribeDynamicsIndependentOfPeakVolume() throws Exception {
        JSONArray even=new JSONArray(), loud=new JSONArray(), pulsed=new JSONArray();
        for(int i=0;i<60;i++){even.put(40);loud.put(180);pulsed.put(i%2==0?2:180);}
        assertEquals(Waveform.describe(even).toString(),Waveform.describe(loud).toString());
        assertTrue(Waveform.describe(pulsed).getDouble(2)>.8);
        assertTrue(Waveform.describe(pulsed).getDouble(1)>.45);
        assertTrue(Waveform.accepts("https://wave.sndcdn.com/test_m.json"));
        assertFalse(Waveform.accepts("https://wave.sndcdn.com.example.com/test_m.json"));
        assertFalse(Waveform.accepts("https://wave.sndcdn.com/test.mp3"));
    }
}

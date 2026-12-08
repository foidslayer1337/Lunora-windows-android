package pl.bigp.player;

import android.content.Context;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import org.json.JSONArray;
import org.junit.Test;
import org.junit.runner.RunWith;
import static org.junit.Assert.*;

@RunWith(AndroidJUnit4.class)
public class LiveCatalogTest {
    @Test public void actualProviderReturnsSearchDurationsAndRelatedSongs() throws Exception {
        Context c=InstrumentationRegistry.getInstrumentation().getTargetContext();
        JSONArray tracks=TrackCatalog.batch(c,"tracks","343609555,583011102");
        assertEquals("metadata count "+tracks,2,tracks.length());
        assertTrue("duration "+tracks,tracks.getJSONObject(0).optLong("durationMs")>60000);
        JSONArray related=TrackCatalog.batch(c,"related","343609555");
        assertTrue("related count "+related,related.length()>1);
        assertEquals("sc:343609555",related.getJSONObject(0).optString("seed"));
        assertTrue(related.getJSONObject(0).optLong("durationMs")>0);
        JSONArray results=TrackCatalog.search(c,"Professor Kliq");
        assertTrue(results.length()>1 && results.getJSONObject(0).optLong("durationMs")>0);
        boolean descriptor=false,envelope=false;
        for(int i=0;i<related.length();i++){
            org.json.JSONObject song=related.getJSONObject(i);
            if(!song.optString("genre").isEmpty() || song.optJSONArray("tags")!=null && song.optJSONArray("tags").length()>0)descriptor=true;
            if(!envelope && song.has("waveform"))envelope=Waveform.read(song.getString("waveform")).length()==3;
            if(descriptor && envelope)break;
        }
        assertTrue("Real provider genre or tags",descriptor);
        assertTrue("Real public waveform features",envelope);
        android.util.Log.i("LunoraLive","Provider returned "+results.length()+" search hits, "+tracks.length()+" saved durations, "+related.length()+" related tracks");
    }
}

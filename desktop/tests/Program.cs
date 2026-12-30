using LibVLCSharp.Shared;
using Lunora;
using System.Runtime.InteropServices;

using System.IO.Pipes;
using System.Text.Json;

if (args.Contains("--playlists"))
{
    await LivePlaylists();
    return;
}
LibraryCheck();
if (args.Contains("--library")) return;
CheckPlaylistLinks();
DiscordCheck();
Core.Initialize();
using var engine = new LibVLC(AudioProfile.IsoBands, TrackLevel.Filter, "--no-video");
TrackLevel.SetEnabled(false);
foreach (int rateHz in new[]{44100,48000}) StudioCheck(engine, rateHz);
var path = Path.GetTempFileName();
try
{
    const int rate = 48000, count = rate * 2;
    void Tone(int amplitude)
    {
        using var file = new BinaryWriter(File.Create(path));
        file.Write("RIFF"u8); file.Write(36 + count * 2); file.Write("WAVEfmt "u8);
        file.Write(16); file.Write((short)1); file.Write((short)1); file.Write(rate);
        file.Write(rate * 2); file.Write((short)2); file.Write((short)16);
        file.Write("data"u8); file.Write(count * 2);
        for (int i = 0; i < count; ++i)
            file.Write((short)(amplitude * Math.Sin(Math.Tau * 1000 * i / rate)));
    }
    Tone(12000);
    double Measure(bool enabled, params double[] gains)
    {
        using var player = new MediaPlayer(engine);
        using var media = new Media(engine, path, FromType.FromPath);
        using var done = new ManualResetEventSlim();
        player.Media = media;
        player.SetAudioFormat("S16N", rate, 1);
        var pcm = new List<short>();
        player.SetAudioCallbacks((_, data, n, _) =>
        {
            var samples = new short[n];
            Marshal.Copy(data, samples, 0, (int)n);
            pcm.AddRange(samples);
            if (pcm.Count >= rate) done.Set();
        }, null, null, null, null);
        AudioProfile.Apply(player, true, [0,0,0,-6,0,0]);
        AudioProfile.Apply(player, enabled, gains);
        if (!player.Play() || !done.Wait(8000)) throw new Exception("No decoded PCM");
        player.Stop();
        return Math.Sqrt(pcm.Skip(rate / 2).Take(rate / 2).Average(x => (double)x * x));
    }

    int[] expected = [0,0,1,2,2,3,4,4,5,5];
    for (int i = 0; i < expected.Length; ++i)
        if (AudioProfile.Nearest(31.25 * (1 << i)) != expected[i])
            throw new Exception("Mapping differs from Android");
    var off = Measure(false, 0,0,0,-6,0,0);
    var flat = Measure(true, 0,0,0,0,0,0);
    var cut = Measure(true, 0,0,0,-6,0,0);
    var bass = Measure(true, -6,0,0,0,0,0);
    var bassPreset = Measure(true, 6,4,1,0,-1,0);
    Console.WriteLine($"Mobile bass preset, 1 kHz RMS: {bassPreset:F0}");
    if (bassPreset/off < .46 || bassPreset/off > .56) throw new Exception("Unexpected bass preset headroom");
    var boost = Measure(true, 0,0,0,12,0,0);
    Console.WriteLine($"1 kHz RMS: off {off:F0}, reset {flat:F0}, -6 dB {cut:F0}, bass cut {bass:F0}, boost {boost:F0}");
    if (off < 8200 || off > 8700 || Math.Abs(flat/off-1) > .01 ||
        cut/off < .47 || cut/off > .54 || Math.Abs(bass/off-1) > .04 ||
        boost/off < .97 || boost/off > 1.05) throw new Exception("EQ response outside tolerance");

    TrackLevel.SetEnabled(true);
    var loud = Measure(false, 0,0,0,0,0,0);
    Tone(3000);
    var quiet = Measure(false, 0,0,0,0,0,0);
    var eqQuiet = Measure(true, 0,0,0,2,0,0);
    TrackLevel.SetEnabled(false);
    var raw = Measure(false, 0,0,0,0,0,0);
    Console.WriteLine($"Level PCM original {off:F0}/{raw:F0} normalized {loud:F0}/{quiet:F0}, EQ {eqQuiet:F0}");
    if (Math.Abs(off/raw-4)>.03 || Math.Abs(20*Math.Log10(loud/quiet))>1.3 ||
        Math.Abs(20*Math.Log10(loud/eqQuiet))>1.3 || loud<3300 || loud>4900)
        throw new Exception("Track leveling failed");
    Console.WriteLine("PASS automatic level, bypass, EQ and independent track analysis");
}
finally { File.Delete(path); }

static void StudioCheck(LibVLC engine, int rate)
{
    // One-second, integer-cycle test tones let us measure each band separately
    // through the shipped VLC filters, with no network or sound card.
    int[] tones = Enumerable.Range(0,125).Select(i=>(int)Math.Round(25*Math.Pow(720,i/124d)))
        .Concat(new[]{60,125,250,500,750,1000,2000,3000,4000,8000,16000}).Distinct().Order().ToArray();
    var samples = new short[rate];
    for(int i=0;i<rate;i++)
    {
        double value=0;
        for(int j=0;j<tones.Length;j++)
            value+=400*Math.Sin(Math.Tau*tones[j]*i/rate + Math.PI*j*j/tones.Length);
        samples[i]=checked((short)value);
    }
    string path=Path.GetTempFileName();
    try
    {
        using (var file = new BinaryWriter(File.Create(path)))
        {
            file.Write("RIFF"u8); file.Write(36+rate*4); file.Write("WAVEfmt "u8);
            file.Write(16); file.Write((short)1); file.Write((short)1); file.Write(rate);
            file.Write(rate*2); file.Write((short)2); file.Write((short)16);
            file.Write("data"u8); file.Write(rate*4);
            for(int i=0;i<rate*2;i++) file.Write(samples[i%rate]);
        }
        double[] Spectrum(double[] curve)
        {
            using var player=new MediaPlayer(engine);
            using var media=new Media(engine,path,FromType.FromPath);
            using var done=new ManualResetEventSlim();
            player.Media=media;
            player.SetAudioFormat("S16N",(uint)rate,1);
            var pcm=new List<short>();
            player.SetAudioCallbacks((_,data,n,_)=>{
                var buf=new short[n];
                Marshal.Copy(data,buf,0,(int)n);
                pcm.AddRange(buf);
                if(pcm.Count>=rate*3/2) done.Set();
            },null,null,null,null);
            AudioProfile.Apply(player,true,curve);
            if(!player.Play() || !done.Wait(10000)) throw new Exception("No spectrum");
            player.Stop();
            if(pcm.Any(x=>x is short.MinValue or short.MaxValue)) throw new Exception("Clipped test tones");
            return tones.Select(hz=>{
                double a=0,b=0;
                for(int i=0;i<rate;i++)
                {
                    var (s,c)=Math.SinCos(Math.Tau*hz*i/rate);
                    a+=pcm[i+rate/2]*s; b+=pcm[i+rate/2]*c;
                }
                return 10*Math.Log10(a*a+b*b);
            }).ToArray();
        }
        var original=Spectrum([12,10,-4,0,-6,12]);
        var profile=AudioProfile.Reference();
        var studio=Spectrum(profile);
        var delta=studio.Zip(original,(a,b)=>a-b).ToArray();
        // Piecewise linear target in dB. Fit spectral shape independently of volume.
        double[] points=[0,25,60,95,135,210,320,470,750,1200,1550,2050,3000,4200,8000,11000,13000,16000,24000];
        double[] db=[0,0,-1.5,-1.5,2.3,1.8,-1,1,3.8,1.6,0,-5,-8,-10,-10.6,-10.4,-7,-6,-6];
        double Target(int hz)
        {
            int k=Array.FindIndex(points,v=>v>=hz);
            return db[k-1]+(db[k]-db[k-1])*(hz-points[k-1])/(points[k]-points[k-1]);
        }
        var error=delta.Zip(tones,(v,hz)=>v-Target(hz)).ToArray();
        var offset=error.Average();
        var rms=Math.Sqrt(error.Average(e=>(e-offset)*(e-offset)));
        Console.WriteLine($"Studio {rate} Hz: trim {AudioProfile.Headroom(profile):F2} dB, offset {offset:F2} dB, RMS error {rms:F2} dB");
        Console.WriteLine($"CURVE {rate} "+string.Join(" ",tones.Select((f,i)=>FormattableString.Invariant($"{f}:{delta[i]:F3}"))));
        if(!double.IsFinite(rms) || rms>1.15 || Math.Abs(offset)>3.5) throw new Exception("Unexpected Studio response");
        if(AudioProfile.Bands(profile,false).Any(v=>v!=0) || AudioProfile.Headroom(new double[10])!=0 ||
            AudioProfile.Headroom(Enumerable.Repeat(20d,10).ToArray())<=20) throw new Exception("Studio bypass/headroom");
    }
    finally { File.Delete(path); }
}

static void DiscordCheck()
{
    const string id = "123456789012345678";
    if (DiscordPresence.ValidId("not-an-id") || !DiscordPresence.ValidId(id)) throw new Exception("Invalid Discord ID check");
    var name = "lunora-test-"+Guid.NewGuid().ToString("N");
    using var server = new NamedPipeServerStream(name+"0", PipeDirection.InOut, 1, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);
    using var presence = new DiscordPresence(name);
    using var timeout = new CancellationTokenSource(15000);
    using var reader = new BinaryReader(server);
    using var writer = new BinaryWriter(server);
    JsonElement Receive(int op)
    {
        byte[] header = new byte[8];
        server.ReadExactlyAsync(header,timeout.Token).AsTask().GetAwaiter().GetResult();
        if (BitConverter.ToInt32(header)!=op) throw new Exception("Unexpected opcode");
        return JsonSerializer.Deserialize<JsonElement>(reader.ReadBytes(BitConverter.ToInt32(header,4)));
    }
    void Send(int op, object value)
    {
        var bytes = JsonSerializer.SerializeToUtf8Bytes(value);
        writer.Write(op); writer.Write(bytes.Length); writer.Write(bytes); writer.Flush();
    }
    presence.Update(id,"Pełnia","Artist",5000,180000);
    server.WaitForConnectionAsync(timeout.Token).GetAwaiter().GetResult();
    if (Receive(0).GetProperty("client_id").GetString()!=id) throw new Exception("Discord handshake");
    Send(1,new {evt="READY"});
    var first = Receive(1);
    var song = first.GetProperty("args").GetProperty("activity");
    var times = song.GetProperty("timestamps");
    if (song.GetProperty("details").GetString()!="Pełnia" || song.GetProperty("type").GetInt32()!=2 ||
        times.GetProperty("end").GetInt64()-times.GetProperty("start").GetInt64()!=180) throw new Exception("Activity");
    Send(1,new {nonce=first.GetProperty("nonce").GetString()});
    Send(3,new {ping=1});
    Receive(4);
    presence.Update(id,"Pełnia","Artist",84000,180000);
    var seek = Receive(1);
    if (seek.GetProperty("args").GetProperty("activity").GetProperty("timestamps").GetProperty("start").GetInt64()
        > times.GetProperty("start").GetInt64()-70) throw new Exception("Stale timestamp");
    Send(1,new {nonce=seek.GetProperty("nonce").GetString()});
    presence.Update("","","",0,0);
    if (Receive(1).GetProperty("args").GetProperty("activity").ValueKind!=JsonValueKind.Null) throw new Exception("Presence still active");
    Console.WriteLine("PASS Discord IPC handshake, listening activity, ping, seek and clear");
}

static void CheckPlaylistLinks()
{
    string yt="PLMC9KNkIncKtPzgY-5rmhvj7fax8fdxoj";
    string apple="https://music.apple.com/pl/playlist/rap/pl.u-jV899kpuD1234?l=pl";
    if (Catalog.PlaylistId("https://music.youtube.com/watch?v=abc&list="+yt+"&si=1")!="yt:"+yt ||
        Catalog.PlaylistId("https://www.youtube.com/playlist?list="+yt)!="yt:"+yt ||
        Catalog.PlaylistId("https://soundcloud.com/band/sets/first/?si=z")!="sc:/band/sets/first" ||
        Catalog.PlaylistId("https://on.soundcloud.com/abcDEFG?foo=1")!="short:/abcDEFG" ||
        Catalog.PlaylistId("https://open.spotify.com/intl-pl/playlist/37i9dQZF1DXcBWIGoYBM5M?si=2")!="37i9dQZF1DXcBWIGoYBM5M" ||
        Catalog.Identity(Catalog.PlaylistId(apple)!)!="am:pl.u-jV899kpuD1234" ||
        Catalog.PlaylistId("https://music.apple.com.fake.org/pl/playlist/rap/pl.123456")!=null ||
        Catalog.PlaylistId("https://soundcloud.com/user/track")!=null ||
        Catalog.PlaylistId("https://youtube.com@invalid.com/playlist?list="+yt)!=null ||
        Catalog.Original("yt:javascript:alert")!=null) throw new Exception("URL recognition");
    using var d=JsonDocument.Parse("""{"title":"Test","entries":[{"id":"abcdefghijk","title":"Singer - Beat (Official Music Video)"},{"id":"abcdefghijk","title":"Beat","uploader":"Singer - Topic"},null,{"id":"zzzzzzzzzzz","title":"[Private video]"}]}""");
    var (_,rows)=Catalog.ParseFlat(d.RootElement,true);
    if (rows.Count!=2 || rows[0].Key==rows[1].Key || rows.Any(r=>r.Name!="Beat" || r.Artist!="Singer"))
        throw new Exception("Playlist credits");
    Console.WriteLine("PASS four playlist providers, invalid links, repeat IDs and YouTube credits");
}

static async Task LivePlaylists()
{
    var catalog=new Catalog();
    using var timeout=new CancellationTokenSource(TimeSpan.FromSeconds(150));
    foreach(var url in new[]{
        "https://soundcloud.com/the-concept-band/sets/the-royal-concept-ep",
        "https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb",
        "https://music.youtube.com/playlist?list=PLMC9KNkIncKtPzgY-5rmhvj7fax8fdxoj",
        "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"})
    {
        var key=Catalog.PlaylistId(url)!;
        var (name,rows)=await catalog.ReadPlaylist(key,timeout.Token);
        if(string.IsNullOrEmpty(name)||rows.Count==0||rows.Any(r=>Catalog.Original(r.Id)==null))
            throw new Exception("Invalid playlist metadata");
        if(key.StartsWith("sc:"))
        {
            var batch=await catalog.Batch(rows.Select(r=>r.Id[3..]),false,timeout.Token);
            if(!batch.Any(s=>"sc:"+s.Id==rows[0].Id)) throw new Exception("Missing original SoundCloud ID");
        }
        else if(rows.All(r=>string.IsNullOrEmpty(r.Artist))) throw new Exception("Missing credits");
        Console.WriteLine($"PASS live playlist {Catalog.Provider(key)} {rows.Count}");
        if (!key.StartsWith("sc:"))
        {
            int matched=0;
            foreach (var row in rows.Take(3))
                if (Catalog.Match(row,await catalog.Search(row.Artist+" "+row.Name,timeout.Token))!=null) ++matched;
            Console.WriteLine($"Live catalogue matches {Catalog.Provider(key)} {matched}/3");
        }
    }
}

// Playlists must survive a new version, a damaged file and a lost file.
static void LibraryCheck()
{
    static void Expect(bool ok, string message) { if (!ok) throw new Exception(message); }
    string folder = Path.Combine(Path.GetTempPath(), "lunora-library-" + Guid.NewGuid());
    string store = Path.Combine(folder, "library.json"), copies = Path.Combine(folder, "backups");
    Directory.CreateDirectory(folder);
    try
    {
        // A file written by 2.4.2, before backups and appearance settings existed.
        File.WriteAllText(store, """{"Playlists":[{"Name":"Stara","Songs":[{"Name":"Zażółć","Artist":"Gęśl","Id":"1","DurationMs":61000}]}],"Volume":30}""");
        var old = Library.Open(folder);
        Expect(old.Playlists[0].Songs[0].Name == "Zażółć" && old.Volume == 30 && !old.Restored && old.Look.Auto, "Update lost the library");
        Expect(Directory.GetFiles(copies).Length == 1, "No copy before the first change");
        old.Playlists.Add(new() { Name = "Nowa" });
        old.Look.Tint = 20;
        old.Save();
        var again = Library.Open(folder);
        Expect(string.Join(",", again.Playlists.Select(p => p.Name)) == "Stara,Nowa" && again.Look.Tint == 20, "Save lost data");
        Expect(Directory.GetFiles(copies).Length == 1, "One copy a day");
        foreach (var damaged in new[] { "", "{\"Playlists\": [", "[]", "null", "{\"Playlists\": 3}", "{\"Playlists\": null}" })
        {
            File.WriteAllText(store, damaged);
            var back = Library.Open(folder);
            Expect(back.Restored && back.Playlists[0].Songs[0].Name == "Zażółć", "Not restored from: " + damaged);
            Expect(Directory.GetFiles(folder, "library-damaged-*.json").Any(f => File.ReadAllText(f) == damaged), "Damaged file was not kept");
            Expect(!Library.Open(folder).Restored, "Restored twice");
        }
        File.Delete(store);
        // A damaged newest copy falls back to the one before it.
        File.WriteAllText(Path.Combine(copies, "library-29991231.json"), "{");
        Expect(Library.Open(folder).Playlists[0].Name == "Stara", "Missing file was not restored");
        for (int day = 10; day < 20; day++) File.WriteAllText(Path.Combine(copies, $"library-202001{day}.json"), "{}");
        Library.Open(folder);
        Expect(Directory.GetFiles(copies).Length == 5, "Old copies pile up");
        string fresh = Path.Combine(folder, "fresh");
        Expect(Library.Open(fresh) is { Playlists.Count: 0, Restored: false }, "First start");
        Console.WriteLine("PASS playlists kept across update, damaged file and missing file.");
    }
    finally { Directory.Delete(folder, true); }
}

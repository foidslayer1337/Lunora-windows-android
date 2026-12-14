using LibVLCSharp.Shared;
using Lunora;
using System.Runtime.InteropServices;

using System.IO.Pipes;
using System.Text.Json;

DiscordCheck();
Core.Initialize();
using var engine = new LibVLC(AudioProfile.IsoBands, "--no-video");
var path = Path.GetTempFileName();
try
{
    const int rate = 48000, count = rate * 2;
    using (var file = new BinaryWriter(File.Create(path)))
    {
        file.Write("RIFF"u8); file.Write(36 + count * 2); file.Write("WAVEfmt "u8);
        file.Write(16); file.Write((short)1); file.Write((short)1); file.Write(rate);
        file.Write(rate * 2); file.Write((short)2); file.Write((short)16);
        file.Write("data"u8); file.Write(count * 2);
        for (int i = 0; i < count; ++i)
            file.Write((short)(12000 * Math.Sin(Math.Tau * 1000 * i / rate)));
    }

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
}
finally { File.Delete(path); }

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

using LibVLCSharp.Shared;
using Lunora;
using System.Runtime.InteropServices;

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

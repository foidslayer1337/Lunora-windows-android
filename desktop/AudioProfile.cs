using System.Numerics;
using LibVLCSharp.Shared;

namespace Lunora;

internal static class AudioProfile
{
    internal static readonly int[] Frequencies = [60, 150, 400, 1000, 2400, 15000];
    // Use octave spacing instead of stacking three overlapping filters at 12–16 kHz.
    internal const string IsoBands = "--no-equalizer-vlcfreqs";
    private const double UnityDb = 12.04119982656; // VLC 3 single pass scales dry audio by 0.25.

    // Android assigns each hardware band to the closest control in log frequency.
    internal static int Nearest(double hz)
    {
        int closest = 0;
        for (int i = 1; i < Frequencies.Length; i++)
            if (Math.Abs(Math.Log(hz / Frequencies[i])) < Math.Abs(Math.Log(hz / Frequencies[closest])))
                closest = i;
        return closest;
    }

    // Ten independent ISO gains fitted to a measured correction curve at
    // 44.1/48 kHz. Return a new array so edits never change the reference.
    internal static double[] Reference() =>
        [14.9,10.9,15.5,-14.3,1.5,2.5,-5.5,-1.1,3.2,7.6];

    internal static double[] Bands(double[] gains, bool enabled)
    {
        var bands = new double[10];
        if (!enabled || gains.Length is not (6 or 10)) return bands;
        bool studio = gains.Length == 10;
        int range = studio ? 20 : 12;
        for (int i=0; i<10; i++)
        {
            double value = gains[studio ? i : Nearest(31.25 * (1 << i))];
            bands[i] = double.IsFinite(value) ? Math.Clamp(value,-range,range) : 0;
        }
        return bands;
    }

    // Adjacent bands overlap. Measure the combined complex response rather
    // than assuming the largest individual boost equals the output peak.
    private static class Response
    {
        public static readonly Complex[] Table = Build();
        private static Complex[] Build()
        {
            var result = new List<Complex>();
            foreach (int rate in new[] { 32000,44100,48000,96000 })
            {
                for (double hz=16; hz<rate*.499; hz*=Math.Pow(2,1.0/32))
                {
                    var z = Complex.FromPolarCoordinates(1,-Math.Tau*hz/rate);
                    for (int i=0; i<10; i++)
                    {
                        double center = 31.25 * (1 << i);
                        if (center >= rate*.5) { result.Add(Complex.Zero); continue; }
                        double angle = Math.Tau * center / rate;
                        double edge = angle / Math.Sqrt(2);
                        double width = (Math.Cos(edge)-Math.Cos(angle))/Math.Sin(edge);
                        result.Add(width*(1-z*z) / (1+width-2*Math.Cos(angle)*z+(1-width)*z*z));
                    }
                }
            }
            return result.ToArray();
        }
    }

    internal static double Headroom(double[] bands)
    {
        Span<double> linear = stackalloc double[10];
        for (int i=0;i<10;i++) linear[i] = Math.Pow(10,bands[i]/20)-1;
        double peak = 1;
        var table = Response.Table;
        for (int j=0;j<table.Length;)
        {
            Complex h = Complex.One;
            for (int i=0;i<10;i++) h += linear[i]*table[j++];
            peak = Math.Max(peak,h.Real*h.Real+h.Imaginary*h.Imaginary);
        }
        return Math.Max(bands.Max(),10*Math.Log10(peak));
    }

    internal static void Apply(MediaPlayer player, bool enabled, double[] gains) =>
        ApplyBands(player, Bands(gains,enabled), gains.Length==10);

    internal static void ApplyBands(MediaPlayer player, double[] bands, bool studio)
    {
        if (bands.All(g => g == 0))
        {
            player.UnsetEqualizer();
            return;
        }
        double boost = studio ? Headroom(bands) : Math.Max(0,bands.Max());
        using var eq = new Equalizer();
        for (uint i=0; i<eq.BandCount; ++i) eq.SetAmp((float)bands[i],i);
        eq.SetPreamp((float)(UnityDb - boost));
        player.SetEqualizer(eq);
    }
}

using LibVLCSharp.Shared;

namespace Lunora;

internal static class AudioProfile
{
    internal static readonly int[] Frequencies = [60, 150, 400, 1000, 2400, 15000];
    // Use octave spacing instead of stacking three overlapping filters at 12–16 kHz.
    internal const string IsoBands = "--no-equalizer-vlcfreqs";
    private const double UnityDb = 12.04119982656; // VLC 3 single pass scales dry audio by 0.25.

    internal static void Apply(MediaPlayer player, bool enabled, double[] gains)
    {
        if (!enabled || gains.Length != Frequencies.Length || gains.All(g => g == 0))
        {
            player.UnsetEqualizer();
            return;
        }

        using var eq = new Equalizer();
        double boost = 0;
        for (uint i = 0; i < eq.BandCount; ++i)
        {
            // BandFrequency() always reports VLC's default table, even in ISO mode.
            double hz = 31.25 * (1 << (int)i);
            int hi = Array.FindIndex(Frequencies, f => f >= hz);
            double gain;
            if (hi < 0) gain = gains[^1];
            else if (hi == 0) gain = gains[0];
            else
            {
                double mix = Math.Log(hz / Frequencies[hi-1]) /
                             Math.Log((double)Frequencies[hi] / Frequencies[hi-1]);
                gain = gains[hi-1] + mix * (gains[hi] - gains[hi-1]);
            }
            gain = Math.Clamp(gain, -12, 12);
            boost = Math.Max(boost, gain);
            eq.SetAmp((float)gain, i);
        }
        // Leave headroom for positive gains and the overlap of adjacent octaves.
        eq.SetPreamp((float)(UnityDb - boost - Math.Min(1.5, boost * .2)));
        player.SetEqualizer(eq);
    }
}

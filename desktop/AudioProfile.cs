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
            double gain = Math.Clamp(gains[Nearest(hz)], -12, 12);
            boost = Math.Max(boost, gain);
            eq.SetAmp((float)gain, i);
        }
        // Use the phone's software playback headroom, without an extra level cut.
        eq.SetPreamp((float)(UnityDb - boost));
        player.SetEqualizer(eq);
    }
}

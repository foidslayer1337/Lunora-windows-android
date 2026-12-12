using System.IO;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace Lunora;

internal sealed class Discovery(Catalog catalog)
{
    internal sealed record Feed(string Profile, DateTime Created, int Turn, string Note, List<Song> Songs);
    private static readonly string Cache = Path.Combine(Library.Folder, "discovery.json");
    private static readonly HttpClient Envelopes = new(new HttpClientHandler { AllowAutoRedirect = false })
        { Timeout = TimeSpan.FromSeconds(3), MaxResponseContentBufferSize = 16384 };
    private readonly Dictionary<string, double[]> shapes = [];

    internal static string Profile(IEnumerable<Song> saved)
    {
        string keys = string.Join("\n", saved.Select(s => s.Key).Order(StringComparer.Ordinal));
        return Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(keys)));
    }

    internal static Feed? Read(string profile)
    {
        try
        {
            if (!File.Exists(Cache)) return null;
            var feed = JsonSerializer.Deserialize<Feed>(File.ReadAllText(Cache));
            if (feed?.Profile == profile && feed.Songs is { Count: > 0 and <= 12 } &&
                feed.Songs.All(s => s != null && s.FilePath == "" && Regex.IsMatch(s.Id, "^[0-9]{1,16}$")))
                return feed;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { }
        return null;
    }

    internal static void Save(Feed feed)
    {
        try
        {
            File.WriteAllText(Cache + ".tmp", JsonSerializer.Serialize(feed));
            File.Move(Cache + ".tmp", Cache, true);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    private static string Words(string text) => Regex.Replace(
        Regex.Replace(text.Normalize(NormalizationForm.FormD), @"\p{M}", "").ToLowerInvariant(),
        @"[^\p{L}\p{N}]+", " ").Trim();

    private static string Style(string text) => Words(text) switch
    {
        "hip hop" or "hip hop rap" or "hiphop rap" or "rap hip hop" => "hiphop",
        "r b" or "rnb soul" or "rhythm and blues" => "rnb",
        "drum bass" or "drum and bass" or "drum n bass" or "d n b" => "dnb",
        "lo fi" => "lofi",
        "music" or "original" or "original mix" or "free download" or "remix" or "audio" or
        "various" or "official" or "track" or "soundcloud" or "single" or "new" => "",
        var value => value
    };

    private static string StyleQuery(Song song) =>
        song.Tags.Prepend(song.Genre).FirstOrDefault(tag => Style(tag).Length > 0) ?? "";

    private static Dictionary<string, double> Tags(Song song)
    {
        var result = new Dictionary<string, double>();
        void Add(string tag, double weight)
        {
            if (tag.Length > 0) result[tag] = Math.Max(weight, result.GetValueOrDefault(tag));
        }
        foreach (var label in song.Tags.Prepend(song.Genre))
        {
            var tag = Style(label);
            double weight = label == song.Genre ? 1 : .65;
            Add(tag, weight);
            Add(tag switch
            {
                "trap" or "drill" or "gangsta rap" or "boom bap" or "rap" => "hiphop",
                "deep house" or "tech house" or "progressive house" or "electro house" => "house",
                "indie rock" or "alternative rock" => "rock",
                "liquid dnb" => "dnb", "black metal" or "death metal" => "metal",
                "pop punk" => "punk", _ => ""
            }, weight * .6);
        }
        return result;
    }

    private static double Similarity(Song source, Dictionary<string,double> sourceTags,
                                     Song candidate, Dictionary<string,double> tags)
    {
        double shared = 0, strongest = 0;
        foreach (var (tag, weight) in tags)
        {
            double overlap = Math.Min(weight, sourceTags.GetValueOrDefault(tag));
            shared += overlap;
            strongest = Math.Max(strongest, overlap);
        }
        double score = 5.5 * (.72 * strongest + .28 * Math.Min(1, shared / 1.65));
        if (source.Id.Length > 0 && candidate.Seed == source.Id) score += 1.65;
        if (source.Bpm >= 35 && candidate.Bpm >= 35)
        {
            double distance = Math.Abs(Math.Log2(source.Bpm / candidate.Bpm));
            score += 1.3 * Math.Max(0, 1 - Math.Min(distance, Math.Abs(1 - distance)) / .21);
        }
        if (source.Shape is {Length: 3} a && candidate.Shape is {Length: 3} b)
        {
            double gap = Math.Abs(a[0]-b[0]) + .8*Math.Abs(a[1]-b[1]) + 1.2*Math.Abs(a[2]-b[2]);
            score += 1.7 * Math.Max(0, 1 - gap/.7);
        }
        return score;
    }

    internal static List<Song> Rank(List<Song> saved, List<Song> seeds, List<Song> candidates, int turn)
    {
        var known = saved.Concat(seeds).Select(s => s.Key).ToHashSet();
        var recordings = saved.Concat(seeds).Select(s => Words(s.Artist)+"|"+Words(s.Name)).ToHashSet();
        var unnamed = saved.Where(s => s.Artist is "" or "Z komputera").Select(s => Words(s.Name)).ToHashSet();
        var taste = new Dictionary<string,double>();
        foreach (var song in saved)
            foreach (var (tag, weight) in Tags(song)) taste[tag] = taste.GetValueOrDefault(tag) + weight;
        double top = Math.Max(1, taste.Values.DefaultIfEmpty().Max());
        var reference = seeds.Select(s => (Song:s, Tags:Tags(s))).ToList();
        var pool = new List<(Song Song, string Artist, string Recording, double Score)>();
        var random = new Random(turn);
        foreach (var song in candidates)
        {
            var artist = Words(song.Artist);
            var title = Words(song.Name);
            string recording = artist + "|" + title;
            if (known.Contains(song.Key) || recordings.Contains(recording) || unnamed.Contains(title)) continue;
            var tags = Tags(song);
            double tasteMatch = tags.Select(t => taste.GetValueOrDefault(t.Key)*t.Value/top).DefaultIfEmpty().Max();
            double match = reference.Max(s => Similarity(s.Song, s.Tags, song, tags));
            pool.Add((song, artist, recording, match + .9*tasteMatch + random.NextDouble()*.24));
        }
        var result = new List<Song>();
        var artists = new Dictionary<string,int>();
        while (pool.Count > 0 && result.Count < 12)
        {
            var best = pool.MaxBy(t => t.Score - artists.GetValueOrDefault(t.Artist)*1.35);
            result.Add(best.Song);
            if (best.Artist.Length > 0) artists[best.Artist] = artists.GetValueOrDefault(best.Artist) + 1;
            pool.RemoveAll(t => t.Song.Id == best.Song.Id || t.Recording == best.Recording);
        }
        return result;
    }

    internal static double[] Describe(double[] samples)
    {
        if (samples.Length is < 12 or > 4096 || samples.Any(x => !double.IsFinite(x) || x < 0 || x > 65535)) return [];
        double peak = samples.Order().ElementAt((samples.Length - 1)*95/100);
        if (peak == 0) return [];
        double sum = 0, quiet = 0, variation = 0, previous = 0;
        for (int i = 0; i < samples.Length; i++)
        {
            var level = Math.Min(1, samples[i]/peak);
            sum += level;
            if (level < .4) quiet++;
            if (i > 0) variation += Math.Abs(level-previous);
            previous = level;
        }
        return [sum/samples.Length, quiet/samples.Length, variation/(samples.Length-1)];
    }

    private async Task LoadShape(Song song, CancellationToken ct)
    {
        string url = song.Waveform;
        if (url.Length > 220 || !Regex.IsMatch(url, @"\Ahttps://wave\.sndcdn\.com/[A-Za-z0-9_-]+\.json\z")) return;
        if (shapes.TryGetValue(url, out var cached)) { song.Shape = cached; return; }
        try
        {
            using var doc = JsonDocument.Parse(await Envelopes.GetByteArrayAsync(url, ct));
            if (!doc.RootElement.TryGetProperty("samples",out var samples) || samples.ValueKind != JsonValueKind.Array) return;
            var shape = Describe(samples.EnumerateArray().Select(x => x.TryGetDouble(out var n) ? n : -1).ToArray());
            if (shapes.Count >= 128) shapes.Remove(shapes.Keys.First());
            song.Shape = shapes[url] = shape;
        }
        catch (Exception ex) when (!ct.IsCancellationRequested && ex is HttpRequestException or
                                    OperationCanceledException or JsonException or InvalidOperationException) { }
    }

    private static List<Song> Seeds(List<Song> saved, int turn)
    {
        var groups = saved.GroupBy(song => Style(StyleQuery(song)) is {Length: > 0} style ? style : Words(song.Artist))
            .OrderByDescending(group => group.Count()).Select(group => group.ToList()).ToList();
        var choices = new List<Song>();
        for (int round = 0; choices.Count < Math.Min(saved.Count,3); round++)
        {
            for (int i = 0; i < groups.Count && choices.Count < 3; i++)
            {
                var group = groups[(turn+i)%groups.Count];
                if (round < group.Count) choices.Add(group[(turn+round)%group.Count]);
            }
        }
        return choices;
    }

    internal async Task<Feed> Build(List<Song> saved, string profile, int turn, CancellationToken ct)
    {
        var seeds = Seeds(saved, turn);
        var candidates = new List<Song>();
        foreach (var local in seeds.Where(s => s.FilePath.Length > 0).ToArray())
        {
            if (local.DurationMs == 0 && File.Exists(local.FilePath))
            {
                try { local.UpdateMetadata(await Task.Run(() => Library.Local(local.FilePath, false), ct)); }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            }
            if (StyleQuery(local).Length > 0) continue;
            string artist = local.Artist == "Z komputera" ? "" : local.Artist;
            var matches = await catalog.Search((artist + " " + local.Name).Trim(), ct);
            var exact = artist.Length > 0 ? Catalog.Match(new("",local.Name,artist,""),matches)
                : matches.FirstOrDefault(s => Words(s.Name) == Words(local.Name) && local.DurationMs > 0
                    && Math.Abs(s.DurationMs-local.DurationMs) < 3000);
            if (exact != null) seeds[seeds.IndexOf(local)] = exact;
            else candidates.AddRange(matches);
        }
        var batch = await catalog.Batch(seeds.Select(s => s.Id), true, ct);
        foreach (var seed in seeds)
            if (batch.Find(s => s.Id == seed.Id && s.Seed.Length == 0) is {} source) seed.UpdateMetadata(source);
        candidates.AddRange(batch.Where(s => s.Seed.Length > 0));
        string[] styles = seeds.Select(StyleQuery).Where(x => x.Length > 0).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
        string query = styles.FirstOrDefault() ?? (candidates.Count == 0 ? seeds[0].Artist : "");
        if (query.Length > 0 && query != "Z komputera")
        {
            try { candidates.AddRange(await catalog.Search(query, ct)); }
            catch (Exception ex) when (candidates.Count > 0 && ex is IOException or TimeoutException) { }
        }
        ct.ThrowIfCancellationRequested();
        var shortlist = Rank(saved, seeds, candidates, turn);
        if (seeds.Any(s => s.Waveform.Length > 0))
        {
            using var budget = CancellationTokenSource.CreateLinkedTokenSource(ct);
            budget.CancelAfter(3800);
            try
            {
                foreach (var group in seeds.Concat(shortlist.Take(8)).Chunk(3))
                    await Task.WhenAll(group.Select(s => LoadShape(s, budget.Token)));
            }
            catch (OperationCanceledException) when (!ct.IsCancellationRequested) { }
            ct.ThrowIfCancellationRequested();
            shortlist = Rank(saved, seeds, candidates, turn);
        }
        var note = styles.Length > 0 ? string.Join("  ·  ",styles) : "Podobne do „" + seeds[0].Name + "”";
        return new(profile, DateTime.UtcNow, turn, note, shortlist);
    }
}

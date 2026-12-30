using System.IO;
using System.Text.Json;

namespace Lunora;

internal sealed class ListeningStats
{
    internal sealed record Entry(string Name, string Artist, string Image, long Ms);
    private readonly string path = Path.Combine(Library.Folder, "listening.json");
    private readonly Dictionary<string, Entry> tracks;
    private long position, lastSample, pending;
    private string? favoriteKey;
    internal long TotalMs { get; private set; }
    internal Entry? Favorite => favoriteKey == null ? null : tracks[favoriteKey];
    internal bool SaveFailed { get; private set; }

    internal ListeningStats()
    {
        try
        {
            tracks = File.Exists(path)
                ? JsonSerializer.Deserialize<Dictionary<string, Entry>>(File.ReadAllText(path)) ?? []
                : [];
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException)
        {
            tracks = [];
            SaveFailed = true;
        }
        TotalMs = tracks.Values.Sum(t => t.Ms);
        if (tracks.Count > 0) favoriteKey = tracks.MaxBy(pair => pair.Value.Ms).Key;
    }

    internal void Resume(long at, long now)
    {
        position = Math.Max(0, at);
        lastSample = now;
    }

    // Only the active decoder reports progress. A pause, stall or seek cannot add a jump in media time.
    internal void Progress(Song song, long at, long now)
    {
        if (at < 0 || lastSample == 0 || now < lastSample) return;
        long advanced = at - position;
        if (advanced == 0) return;
        long elapsed = now - lastSample;
        Resume(at, now);
        if (advanced < 0 || advanced > elapsed + 1250) return;
        long heard = Math.Min(advanced, elapsed + 250);
        string key = song.Id.Length > 0 ? "sc:" + song.Id : "file:" + song.FilePath.ToUpperInvariant();
        long previous = tracks.GetValueOrDefault(key)?.Ms ?? 0;
        tracks[key] = new(song.Name, song.Artist, song.Image, previous + heard);
        if (Favorite == null || previous + heard > Favorite.Ms) favoriteKey = key;
        TotalMs += heard;
        pending += heard;
        if (pending >= 15000) Save();
    }

    internal void Stop()
    {
        lastSample = 0;
        Save();
    }

    private void Save()
    {
        if (pending == 0 || SaveFailed) return;
        try
        {
            using (var file = new FileStream(path + ".tmp", FileMode.Create, FileAccess.Write, FileShare.None))
            {
                JsonSerializer.Serialize(file, tracks);
                file.Flush(true);
            }
            File.Move(path + ".tmp", path, true);
            pending = 0;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            SaveFailed = true;
        }
    }
}

using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using System.Globalization;
namespace Lunora;

public sealed record StreamInfo(string Url,string Image,string UserAgent,string Referer, string Format = "Plik lokalny");
public sealed partial class Catalog
{
    internal static readonly HttpClient Http=new() { Timeout=TimeSpan.FromSeconds(18) };
    private readonly SemaphoreSlim slots=new(2);
    private static string Text(JsonElement node,string key) =>
        node.TryGetProperty(key,out var v) && v.ValueKind==JsonValueKind.String ? v.GetString()! : "";
    internal static string CoverUrl(string value, string size = "t300x300")
    {
        if (!Uri.TryCreate(value, UriKind.Absolute, out var uri) || uri.Scheme != "https"
            || !uri.Host.EndsWith(".sndcdn.com", StringComparison.OrdinalIgnoreCase)) return value;
        var path = Regex.Replace(uri.AbsolutePath, @"-(original|t\d+x\d+|large|crop)\.(png|jpe?g)$",
            "-" + size + ".jpg", RegexOptions.IgnoreCase);
        return new UriBuilder(uri) { Path = path }.Uri.AbsoluteUri;
    }
    private static string Image(JsonElement node)
    {
        var url = Text(node, "thumbnail");
        if (url.Length == 0 && node.TryGetProperty("thumbnails", out var images) && images.ValueKind == JsonValueKind.Array)
            url = images.EnumerateArray().Select(t => Text(t, "url")).LastOrDefault(t => t.StartsWith("https://")) ?? "";
        return CoverUrl(url);
    }
    private readonly Dictionary<string, (StreamInfo Stream, long Until)> addresses = new();
    private readonly Dictionary<string, Lookup> lookups = new();
    private sealed class Lookup
    {
        internal readonly CancellationTokenSource Stop = new();
        internal Task<StreamInfo> Task = null!;
        internal int Listeners;
    }
    private async Task<JsonDocument> Extract(string[] args,CancellationToken cancel)
    {
        await slots.WaitAsync(cancel).ConfigureAwait(false);
        try
        {
            using var timeout=CancellationTokenSource.CreateLinkedTokenSource(cancel);
            timeout.CancelAfter(TimeSpan.FromSeconds(45));
            string exe=Path.Combine(AppContext.BaseDirectory,"tools","yt-dlp.exe");
            var start=new ProcessStartInfo(exe) { UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true,RedirectStandardError=true,StandardOutputEncoding=Encoding.UTF8 };
            foreach(string arg in new[]{"--ignore-config","--simulate","--cache-dir",Path.Combine(Library.Folder,"extractor-cache"),"--encoding","utf-8","--no-warnings","--socket-timeout","10","--retries","1","--dump-single-json"}.Concat(args)) start.ArgumentList.Add(arg);
            using var proc=Process.Start(start) ?? throw new IOException("Nie udało się uruchomić wyszukiwania.");
            using var stop=timeout.Token.Register(()=>{ try{proc.Kill(true);}catch(InvalidOperationException){} });
            var output=proc.StandardOutput.ReadToEndAsync();
            var errors=proc.StandardError.ReadToEndAsync();
            await proc.WaitForExitAsync().ConfigureAwait(false);
            string json=await output.ConfigureAwait(false); await errors.ConfigureAwait(false);
            cancel.ThrowIfCancellationRequested();
            if(timeout.IsCancellationRequested)throw new TimeoutException("SoundCloud nie odpowiedział na czas.");
            if(proc.ExitCode!=0)throw new IOException("SoundCloud nie udostępnił wyniku. Spróbuj ponownie.");
            return JsonDocument.Parse(json);
        }
        finally { slots.Release(); }
    }
    public async Task<List<Song>> Search(string query,CancellationToken ct)
    {
        var match=Regex.Match(query,@"^(?:https://open\.spotify\.com/(?:intl-[a-z]+/)?track/|spotify:track:)([a-zA-Z0-9]{22})(?:[?#].*)?$");
        if(match.Success){
            using var meta=JsonDocument.Parse(await Http.GetStringAsync("https://open.spotify.com/oembed?url=https://open.spotify.com/track/"+match.Groups[1].Value,ct));
            query=Text(meta.RootElement,"title");
        }
        if (string.IsNullOrWhiteSpace(query)) return [];
        return await Metadata("search", Uri.EscapeDataString(query.Trim()), ct);
    }

    internal Task<List<Song>> Batch(IEnumerable<string> ids, bool related, CancellationToken ct)
    {
        var selected = ids.Where(id => Regex.IsMatch(id, "^[0-9]{1,16}$"))
            .Distinct().Take(related ? 3 : 16).ToArray();
        return selected.Length == 0 ? Task.FromResult(new List<Song>())
            : Metadata(related ? "discovery" : "tracks", string.Join(",",selected), ct);
    }

    private async Task<List<Song>> Metadata(string mode, string value, CancellationToken ct)
    {
        var directory = Path.Combine(AppContext.BaseDirectory, "catalog");
        using var doc = await Extract(["--plugin-dirs",directory,"--flat-playlist","--",
            $"lunora:{mode}:{value}"],ct).ConfigureAwait(false);
        return doc.RootElement.GetProperty("entries").EnumerateArray().Where(e=>e.ValueKind==JsonValueKind.Object)
            .Select(ReadSong).Where(s=>Regex.IsMatch(s.Id,"^[0-9]{1,16}$") && s.Name.Length>0).ToList();
    }

    private static Song ReadSong(JsonElement entry)
    {
        static double Number(JsonElement e, string key) =>
            e.TryGetProperty(key, out var item) && double.TryParse(item.ToString(), NumberStyles.Float,
                CultureInfo.InvariantCulture, out var value) && double.IsFinite(value) ? value : 0;
        var bpm = Number(entry, "lunora_bpm");
        return new Song
        {
            Id = Text(entry,"id"), Name = Text(entry,"title"), Artist = Text(entry,"uploader"),
            Image = Image(entry), DurationMs = (long)Math.Round(Number(entry,"duration")*1000),
            Genre = Text(entry,"lunora_genre"), Seed = Text(entry,"lunora_seed"),
            Waveform = Text(entry,"lunora_wave"), Bpm = bpm is >= 35 and <= 300 ? bpm : 0,
            Tags = entry.TryGetProperty("lunora_tags", out var tags) && tags.ValueKind == JsonValueKind.Array
                ? tags.EnumerateArray().Where(t => t.ValueKind == JsonValueKind.String)
                    .Take(18).Select(t => t.GetString()!).ToArray() : []
        };
    }
    public bool DataSaver { get; set; }
    internal static string SortOrder(bool saver) =>
        saver ? "abr:96,tbr:96,+size,proto" : "quality,abr,tbr,asr,proto";
    internal static string FormatLabel(JsonElement root)
    {
        string codec = Text(root, "acodec");
        if (codec is "" or "none" or "unknown") codec = Text(root, "ext");
        if (codec.StartsWith("mp4a")) codec = "AAC";
        var label = "SoundCloud" + (codec.Length > 0 ? " · " + codec.ToUpperInvariant() : "");
        foreach (var key in new[] { "abr", "tbr" })
            if (root.TryGetProperty(key, out var v) && v.ValueKind == JsonValueKind.Number &&
                v.TryGetDouble(out var rate) && rate > 0) return $"{label} · {rate:0} kb/s";
        return label;
    }

    public async Task<StreamInfo> Resolve(Song song, CancellationToken ct)
    {
        ct.ThrowIfCancellationRequested();
        if (song.FilePath.Length > 0) return File.Exists(song.FilePath)
            ? new(song.FilePath, song.Image, "", "") : throw new FileNotFoundException("Plik został przeniesiony lub usunięty.");
        if (!Regex.IsMatch(song.Id, @"^\d{1,16}$")) throw new InvalidDataException("Błędny identyfikator nagrania.");
        bool saver = DataSaver;
        string key = saver ? song.Id + ":save" : song.Id;
        Lookup lookup;
        lock (lookups)
        {
            if (addresses.TryGetValue(key, out var hit) && hit.Until > Environment.TickCount64) return hit.Stream;
            if (!lookups.TryGetValue(key, out lookup!))
            {
                lookup = new Lookup();
                lookups[key] = lookup;
                lookup.Task = Task.Run(() => FindStream(song.Id, key, saver, lookup));
            }
            lookup.Listeners++;
        }
        try { return await lookup.Task.WaitAsync(ct).ConfigureAwait(false); }
        finally
        {
            lock (lookups)
            {
                if (--lookup.Listeners == 0 && !lookup.Task.IsCompleted && lookups.GetValueOrDefault(key) == lookup)
                {
                    lookups.Remove(key);
                    lookup.Stop.Cancel();
                }
            }
        }
    }

    private async Task<StreamInfo> FindStream(string id, string key, bool saver, Lookup lookup)
    {
        try
        {
            const string audio = "bestaudio[format_id!=download][ext~='^(m4a|aac|mp3|opus|ogg|webm|mp4)$']";
            const string full = audio + "[format_id!*=preview]";
            using var doc = await Extract(["--no-playlist", "-f", full + "/" + audio,
                "--format-sort-force", "-S", SortOrder(saver), "--", "https://api.soundcloud.com/tracks/" + id],
                lookup.Stop.Token).ConfigureAwait(false);
            var root = doc.RootElement;
            string url = Text(root, "url");
            if (!Uri.TryCreate(url, UriKind.Absolute, out var uri) || uri.Scheme != "https") throw new IOException("Brak strumienia audio.");
            bool headers = root.TryGetProperty("http_headers", out var h) && h.ValueKind == JsonValueKind.Object;
            var info = new StreamInfo(url, Image(root), headers ? Text(h,"User-Agent") : "", headers ? Text(h,"Referer") : "", FormatLabel(root));
            lock (lookups)
            {
                if (lookups.GetValueOrDefault(key) == lookup)
                {
                    if (addresses.Count >= 12) addresses.Remove(addresses.MinBy(x => x.Value.Until).Key);
                    addresses[key] = (info, Environment.TickCount64 + 240_000);
                }
            }
            return info;
        }
        finally
        {
            lock (lookups)
            {
                if (lookups.GetValueOrDefault(key) == lookup) lookups.Remove(key);
                lookup.Stop.Dispose();
            }
        }
    }
    public void Invalidate(Song song, StreamInfo stream)
    {
        lock (lookups)
        {
            foreach (string key in new[] { song.Id, song.Id + ":save" })
                if (addresses.TryGetValue(key, out var entry) && entry.Stream.Url == stream.Url) addresses.Remove(key);
        }
    }
    private static string? SpotifyPlaylist(string text)
    {
        var m=Regex.Match(text.Trim(),@"^(?:https://open\.spotify\.com/(?:intl-[a-z]+/)?(?:embed/)?playlist/|spotify:playlist:)([A-Za-z0-9]{22})/?(?:[?#].*)?$");
        return m.Success?m.Groups[1].Value:null;
    }
    private async Task<(string,List<Missing>)> ReadSpotify(string id,CancellationToken ct)
    {
        string html=await Http.GetStringAsync("https://open.spotify.com/embed/playlist/"+id,ct);
        var m=Regex.Match(html,@"<script\b[^>]*\bid=""__NEXT_DATA__""[^>]*>(.*?)</script>",RegexOptions.Singleline);
        if(!m.Success)throw new IOException("Spotify nie zwróciło publicznego podglądu playlisty.");
        using var doc=JsonDocument.Parse(m.Groups[1].Value);
        var entity=doc.RootElement.GetProperty("props").GetProperty("pageProps").GetProperty("state").GetProperty("data").GetProperty("entity");
        var rows=new List<Missing>();var seen=new Dictionary<string,int>();
        foreach(var t in entity.GetProperty("trackList").EnumerateArray()){
            var track=Regex.Match(Text(t,"uri"),@"^spotify:track:([a-zA-Z0-9]{22})$");
            if(!track.Success)continue;
            string key=track.Groups[1].Value;
            int occurrence=seen.GetValueOrDefault(key);seen[key]=occurrence+1;
            rows.Add(new(key+"#"+occurrence,Text(t,"title"),Text(t,"subtitle"),key));
        }
        if(rows.Count==0)throw new IOException("W podglądzie Spotify brakuje utworów.");
        return (Text(entity,"title"),rows);
    }
    public static Song? Match(Missing t,IEnumerable<Song> candidates)
    {
        static string[] Words(string s)=>Regex.Matches(Regex.Replace(s.Normalize(NormalizationForm.FormD),@"\p{M}","").ToLowerInvariant(),@"[\p{L}\p{N}]+").Select(m=>m.Value).ToArray();
        var title=Words(t.Name);var artist=Words(t.Artist.Split(',',';','·')[0]);
        if(title.Length==0||artist.Length==0)return null;
        return candidates.Select(s=>(song:s,words:Words(s.Name),by:Words(s.Artist)))
            .Where(c=>title.All(w=>c.words.Contains(w))&&artist.All(w=>c.words.Contains(w)||c.by.Contains(w))
              &&new[]{"remix","cover","slowed","sped","instrumental","nightcore","live","edit"}.All(w=>title.Contains(w)==c.words.Contains(w)))
            .OrderByDescending(c=>(double)title.Length/c.words.Length+(artist.SequenceEqual(c.by)?1:0)).Select(c=>c.song).FirstOrDefault();
    }
}

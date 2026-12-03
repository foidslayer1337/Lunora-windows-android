using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
namespace Lunora;

public sealed record StreamInfo(string Url,string Image,string UserAgent,string Referer);
public sealed class Catalog
{
    internal static readonly HttpClient Http=new() { Timeout=TimeSpan.FromSeconds(18) };
    private readonly SemaphoreSlim slots=new(2);
    private static string Text(JsonElement node,string key) =>
        node.TryGetProperty(key,out var v) && v.ValueKind==JsonValueKind.String ? v.GetString()! : "";
    private static string Image(JsonElement node)
    {
        if(Text(node,"thumbnail") is {Length:>0} img) return img;
        return node.TryGetProperty("thumbnails",out var list) && list.ValueKind==JsonValueKind.Array
            ? list.EnumerateArray().Select(t=>Text(t,"url")).LastOrDefault(t=>t.StartsWith("https://")) ?? "" : "";
    }
    private async Task<JsonDocument> Extract(string[] args,CancellationToken cancel)
    {
        await slots.WaitAsync(cancel);
        try
        {
            using var timeout=CancellationTokenSource.CreateLinkedTokenSource(cancel);
            timeout.CancelAfter(TimeSpan.FromSeconds(45));
            string exe=Path.Combine(AppContext.BaseDirectory,"tools","yt-dlp.exe");
            var start=new ProcessStartInfo(exe) { UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true,RedirectStandardError=true,StandardOutputEncoding=Encoding.UTF8 };
            foreach(string arg in new[]{"--ignore-config","--encoding","utf-8","--no-warnings","--socket-timeout","10","--retries","1","--dump-single-json"}.Concat(args)) start.ArgumentList.Add(arg);
            using var proc=Process.Start(start) ?? throw new IOException("Nie udało się uruchomić wyszukiwania.");
            using var stop=timeout.Token.Register(()=>{ try{proc.Kill(true);}catch(InvalidOperationException){} });
            var output=proc.StandardOutput.ReadToEndAsync();
            var errors=proc.StandardError.ReadToEndAsync();
            await proc.WaitForExitAsync();
            string json=await output; await errors;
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
        using var doc=await Extract(["--flat-playlist","--","scsearch12:"+query],ct);
        return doc.RootElement.GetProperty("entries").EnumerateArray().Where(e=>e.ValueKind==JsonValueKind.Object)
            .Select(e=>new Song{Id=e.GetProperty("id").ToString(),Name=Text(e,"title"),Artist=Text(e,"uploader"),Image=Image(e)})
            .Where(s=>Regex.IsMatch(s.Id,@"^\d{1,16}$")).ToList();
    }
    public async Task<StreamInfo> Resolve(Song song,CancellationToken ct)
    {
        if(song.FilePath.Length>0) return File.Exists(song.FilePath) ? new(song.FilePath,song.Image,"","") : throw new FileNotFoundException("Plik został przeniesiony lub usunięty.");
        if(!Regex.IsMatch(song.Id,@"^\d{1,16}$"))throw new InvalidDataException("Błędny identyfikator nagrania.");
        using var doc=await Extract(["--no-playlist","-f","bestaudio[protocol=https]/best[protocol=https]/bestaudio/best","--","https://api.soundcloud.com/tracks/"+song.Id],ct);
        var root=doc.RootElement;
        string url=Text(root,"url");
        if(!Uri.TryCreate(url,UriKind.Absolute,out var uri)||uri.Scheme!="https")throw new IOException("Brak dostępnego strumienia.");
        bool headers=root.TryGetProperty("http_headers",out var h)&&h.ValueKind==JsonValueKind.Object;
        return new(url,Image(root),headers?Text(h,"User-Agent"):"",headers?Text(h,"Referer"):"");
    }
    public static string? PlaylistId(string text)
    {
        var m=Regex.Match(text.Trim(),@"^(?:https://open\.spotify\.com/(?:intl-[a-z]+/)?(?:embed/)?playlist/|spotify:playlist:)([A-Za-z0-9]{22})/?(?:[?#].*)?$");
        return m.Success?m.Groups[1].Value:null;
    }
    public async Task<(string,List<Missing>)> ReadPlaylist(string id,CancellationToken ct)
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
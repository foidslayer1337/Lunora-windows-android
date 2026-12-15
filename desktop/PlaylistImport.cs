using System.IO;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace Lunora;

public sealed partial class Catalog
{
    // Keep Spotify's existing bare keys so old libraries still resume.
    public static string? PlaylistId(string text)
    {
        text=text.Trim();
        if (text.Length>2048) return null;
        var spotify=SpotifyPlaylist(text);
        if (spotify!=null) return spotify;
        if (!Uri.TryCreate(text,UriKind.Absolute,out var uri) || uri.Scheme!="https" ||
            uri.UserInfo.Length!=0 || !uri.IsDefaultPort) return null;
        string path=uri.AbsolutePath.TrimEnd('/');
        switch(uri.Host)
        {
            case "music.youtube.com": case "www.youtube.com": case "youtube.com": case "m.youtube.com": case "youtu.be":
                if (uri.Host=="youtu.be" ? !Regex.IsMatch(path,@"^/[\w-]{11}$") : path is not ("/playlist" or "/watch")) return null;
                var list=Regex.Match(uri.Query,@"[?&]list=([A-Za-z0-9_-]{10,128})(?:&|$)");
                return list.Success ? "yt:"+list.Groups[1].Value : null;
            case "music.apple.com":
                if (Regex.IsMatch(path,@"^/[a-zA-Z]{2}/playlist/(?:[A-Za-z0-9%._~-]+/)?pl\.[A-Za-z0-9_-]{5,128}$"))
                    return "am:"+path;
                break;
            case "www.soundcloud.com": case "m.soundcloud.com": case "soundcloud.com":
                if (Regex.IsMatch(path,@"^/[\w-]+/sets/[\w-]+$")) return "sc:"+path;
                break;
            case "on.soundcloud.com":
                if (Regex.IsMatch(path,@"^/[a-zA-Z0-9_-]{4,80}$")) return "short:"+path;
                break;
        }
        return null;
    }

    internal static string Provider(string key) => key switch
    {
        "" => "", _ when key.StartsWith("am:") => "Apple Music",
        _ when key.StartsWith("yt:") => "YouTube Music",
        _ when key.StartsWith("sc:") || key.StartsWith("short:") => "SoundCloud",
        _ => "Spotify"
    };

    internal static string Identity(string key) =>
        key.StartsWith("am:") ? "am:"+key.Split('/').Last() : key;

    internal static string? Original(string id)
    {
        if (Regex.IsMatch(id,@"^[A-Za-z0-9]{22}$")) return "https://open.spotify.com/track/"+id;
        if (Regex.IsMatch(id,@"^yt:[A-Za-z0-9_-]{11}$")) return "https://music.youtube.com/watch?v="+id[3..];
        if (Regex.IsMatch(id,@"^am:[a-zA-Z]{2}/[0-9]{1,20}$")) return "https://music.apple.com/"+id[3..5]+"/song/"+id[6..];
        if (Regex.IsMatch(id,@"^sc:[0-9]{1,16}$")) return "https://api.soundcloud.com/tracks/"+id[3..];
        return null;
    }

    public async Task<(string Name,List<Missing> Rows)> ReadPlaylist(string id,CancellationToken ct)
    {
        if (id.StartsWith("am:"))
            return ParseApple(await Http.GetStringAsync("https://music.apple.com"+id[3..],ct),id.Substring(4,2));
        if (!id.Contains(':')) return await ReadSpotify(id,ct);
        bool youtube=id.StartsWith("yt:");
        var url=youtube ? "https://www.youtube.com/playlist?list="+id[3..] :
            id.StartsWith("short:") ? "https://on.soundcloud.com"+id[6..] : "https://soundcloud.com"+id[3..];
        try
        {
            using var doc=await Extract(["--flat-playlist","--yes-playlist","--",url],ct);
            return ParseFlat(doc.RootElement,youtube);
        }
        catch(Exception ex) when(ex is IOException or TimeoutException or JsonException)
        {
            throw new IOException(Provider(id)+" nie zwrócił publicznej playlisty. Sprawdź link, dostęp i połączenie.",ex);
        }
    }

    private static void Append(List<Missing> rows,Dictionary<string,int> seen,string id,string title,string artist)
    {
        var n=seen.GetValueOrDefault(id);
        seen[id]=n+1;
        rows.Add(new Missing(id+"#"+n,title.Trim(),artist.Trim(),id));
    }

    internal static (string,List<Missing>) ParseFlat(JsonElement data,bool youtube)
    {
        var rows=new List<Missing>();
        var seen=new Dictionary<string,int>();
        if (data.TryGetProperty("entries",out var entries) && entries.ValueKind==JsonValueKind.Array)
        foreach (var item in entries.EnumerateArray())
        {
            if (item.ValueKind!=JsonValueKind.Object) continue;
            var id=Text(item,"id");
            if (!youtube)
            {
                if (Regex.IsMatch(id,@"^[0-9]{1,16}$"))
                    Append(rows,seen,"sc:"+id,Text(item,"title") is {Length:>0} name?name:"Nagranie "+id,"SoundCloud");
                continue;
            }
            if (!Regex.IsMatch(id,@"^[a-zA-Z0-9_-]{11}$")) continue;
            string title=Text(item,"title");
            if (title is "" or "[Deleted video]" or "[Private video]") continue;
            string by=Text(item,"uploader");
            if (by.Length==0) by=Text(item,"channel");
            by=Regex.Replace(by,@"(?: - Topic|VEVO)$","",RegexOptions.IgnoreCase);
            title=Regex.Replace(title,@"\s*[\[(](?:official\s+)?(?:music\s+video|audio|video|lyric video|lyrics|visualizer|hd|4k)[\])]\s*$","",RegexOptions.IgnoreCase);
            var pair=Regex.Split(title,@"\s+[-–—]\s+");
            if (pair.Length>=2) { by=pair[0]; title=string.Join(" - ",pair.Skip(1)); }
            Append(rows,seen,"yt:"+id,title,by);
        }
        if (rows.Count==0) throw new InvalidDataException("Brak dostępnych utworów. Wklej link do publicznej playlisty.");
        var titleText=Text(data,"title");
        return (titleText.Length>0?titleText:youtube?"YouTube Music":"SoundCloud",rows);
    }

    internal static (string,List<Missing>) ParseApple(string html,string region)
    {
        var script=Regex.Match(html,@"<script\b[^>]*\bid=[""']serialized-server-data[""'][^>]*>(.*?)</script>",RegexOptions.Singleline);
        if (!script.Success) throw new InvalidDataException("Apple Music nie udostępnia podglądu tej playlisty.");
        using var doc=JsonDocument.Parse(script.Groups[1].Value);
        var root=doc.RootElement;
        var pages=root.ValueKind==JsonValueKind.Array?root:root.GetProperty("data");
        var rows=new List<Missing>();
        var seen=new Dictionary<string,int>();
        string title="Apple Music";
        foreach (var page in pages.EnumerateArray())
        {
            if (!page.TryGetProperty("data",out var data) || data.ValueKind!=JsonValueKind.Object ||
                !data.TryGetProperty("sections",out var sections)) continue;
            foreach (var section in sections.EnumerateArray())
            {
                if (!section.TryGetProperty("items",out var items)) continue;
                string kind=Text(section,"itemKind");
                foreach (var item in items.EnumerateArray())
                {
                    if (kind=="containerDetailHeaderLockup" && Text(item,"title").Length>0) title=Text(item,"title");
                    if (kind!="trackLockup" || !item.TryGetProperty("contentDescriptor",out var desc) ||
                        !desc.TryGetProperty("identifiers",out var ids) || !ids.TryGetProperty("storeAdamID",out var value)) continue;
                    var artist=Text(item,"artistName");
                    if (artist.Length==0 && item.TryGetProperty("subtitleLinks",out var links) && links.ValueKind==JsonValueKind.Array)
                        artist=string.Join(", ",links.EnumerateArray().Select(x=>Text(x,"title")));
                    if (Regex.IsMatch(value.ToString(),@"^[0-9]{1,20}$") && Text(item,"title").Length>0)
                        Append(rows,seen,"am:"+region+"/"+value,Text(item,"title"),artist);
                }
            }
            if (rows.Count>0) break;
        }
        if (rows.Count==0) throw new InvalidDataException("Brak utworów w publicznym podglądzie Apple Music.");
        return (title,rows);
    }
}

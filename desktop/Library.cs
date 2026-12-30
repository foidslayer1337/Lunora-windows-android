using System.ComponentModel;
using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;
namespace Lunora;

public sealed class Song : INotifyPropertyChanged
{
    public string Name { get; set; } = "";
    public string Artist { get; set; } = "";
    public string Id { get; set; } = "";
    public string FilePath { get; set; } = "";
    public string Image { get; set; } = "";
    public string ImportKey { get; set; } = "";
    public int? ImportPosition { get; set; }
    public string Genre { get; set; } = "";
    public string[] Tags { get; set; } = [];
    public double Bpm { get; set; }
    public string Waveform { get; set; } = "";
    [JsonIgnore] public string Seed { get; set; } = "";
    [JsonIgnore] internal double[]? Shape { get; set; }
    private long durationMs;
    public long DurationMs
    {
        get => durationMs;
        set
        {
            if (value <= 0 || durationMs == value) return;
            durationMs = value;
            PropertyChanged?.Invoke(this, new(nameof(DurationText)));
        }
    }
    [JsonIgnore] public string DurationText => FormatTime(DurationMs);
    public static string FormatTime(long ms) => ms <= 0 ? "—" : ms >= 3600000
        ? $"{ms/3600000}:{ms/60000%60:00}:{ms/1000%60:00}" : $"{ms/60000}:{ms/1000%60:00}";
    public Song Copy() => new()
    {
        Name = Name, Artist = Artist, Id = Id, FilePath = FilePath, Image = Image,
        Genre = Genre, Tags = Tags, Bpm = Bpm, Waveform = Waveform, DurationMs = DurationMs
    };
    public void UpdateMetadata(Song source)
    {
        if (source.Genre.Length > 0) Genre = source.Genre;
        if (source.Tags.Length > 0) Tags = source.Tags;
        if (source.Bpm > 0) Bpm = source.Bpm;
        if (source.Waveform.Length > 0) Waveform = source.Waveform;
        if (DurationMs == 0) DurationMs = source.DurationMs;
    }
    [JsonIgnore] public string Key => Id.Length > 0 ? Id : FilePath;
    private bool current;
    [JsonIgnore] public bool Current { get => current; set { if(current==value)return;current=value;PropertyChanged?.Invoke(this,new(nameof(Current))); } }
    private bool playing;
    [JsonIgnore] public bool Playing { get => playing; set { if (playing == value) return; playing = value; PropertyChanged?.Invoke(this,new(nameof(Playing))); } }
    public event PropertyChangedEventHandler? PropertyChanged;
}
public sealed record Missing(string Key,string Name,string Artist,string Id)
{
    public int? Position { get; init; }
    public override string ToString() => Artist+" — "+Name;
}
public sealed class Playlist
{
    public string Name { get; set; } = "";
    public string Spotify { get; set; } = "";
    public string Source { get; set; } = "";
    [JsonIgnore] public string SourceLabel => Catalog.Provider(Source.Length>0?Source:Spotify);
    public bool Shuffle { get; set; }
    public List<Song> Songs { get; set; } = [];
    public List<Missing> Missing { get; set; } = [];
    [JsonIgnore] public string Cover => Songs.FirstOrDefault(s => s.Image.Length > 0)?.Image ?? "";
    [JsonIgnore] public string Summary
    {
        get
        {
            long minutes = Songs.Sum(s => s.DurationMs) / 60000;
            return Songs.Count + " utw." + (minutes == 0 ? "" : minutes < 60 ? $"  ·  {minutes} min" : $"  ·  {minutes/60} h {minutes%60} min");
        }
    }
    public override string ToString() => Name;
}
public sealed class Library
{
    public List<Playlist> Playlists { get; set; } = [];
    public Dictionary<string,double[]> Presets { get; set; } = [];
    public bool Eq { get; set; } = true;
    public double[] Gains { get; set; } = new double[6];
    // Keep classic settings intact when switching profiles or downgrading.
    public bool Studio { get; set; }
    public double[] StudioGains { get; set; } = AudioProfile.Reference();
    public Dictionary<string,double[]> StudioPresets { get; set; } = [];
    [System.Text.Json.Serialization.JsonIgnore]
    public double[] ActiveGains => Studio ? StudioGains : Gains;
    public bool Normalize { get; set; } = true;
    public bool DataSaver { get; set; }
    public string DiscordId { get; set; } = "";
    public bool DiscordEnabled { get; set; }
    public int Volume { get; set; } = 75;
    public Look Look { get; set; } = new();
    /// <summary>Set when the playlists came from a backup copy.</summary>
    [JsonIgnore] public bool Restored { get; private set; }
    public static readonly string Folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Lunora");
    private string store = "";
    public static Library Open() => Open(Folder);
    /// <summary>Read the library, or the newest good copy when the file is damaged or missing.</summary>
    internal static Library Open(string folder)
    {
        string store = Path.Combine(folder, "library.json"), copies = Path.Combine(folder, "backups");
        Directory.CreateDirectory(folder);
        Library? library = null;
        if (File.Exists(store))
        {
            try { library = Read(store); }
            catch (Exception ex) when (ex is JsonException or InvalidDataException)
            {
                // Keep the damaged file for a manual rescue. Never write over it.
                File.Move(store, Path.Combine(folder, $"library-damaged-{DateTime.Now:yyyyMMdd-HHmmssfff}.json"));
            }
        }
        if (library != null)
        {
            library.store = store;
            if (library.Playlists.Count > 0) Protect(store, copies);
            return library;
        }
        foreach (var copy in Copies(copies))
        {
            try { library = Read(copy.FullName); }
            catch (Exception ex) when (ex is JsonException or InvalidDataException or IOException or UnauthorizedAccessException) { continue; }
            library.store = store;
            library.Restored = true;
            library.Save();
            return library;
        }
        return new() { store = store };
    }
    private static Library Read(string path)
    {
        var library = JsonSerializer.Deserialize<Library>(File.ReadAllText(path));
        if (library?.Playlists == null) throw new InvalidDataException("Nie można odczytać biblioteki.");
        library.Look ??= new();
        library.Presets ??= [];
        library.StudioPresets ??= [];
        return library;
    }
    private static IEnumerable<FileInfo> Copies(string folder) => !Directory.Exists(folder) ? [] :
        new DirectoryInfo(folder).GetFiles("library-*.json").OrderByDescending(f => f.Name, StringComparer.Ordinal);
    /// <summary>One copy a day, made before this version of the app gets to change the playlists.</summary>
    private static void Protect(string store, string folder)
    {
        try
        {
            Directory.CreateDirectory(folder);
            string copy = Path.Combine(folder, $"library-{DateTime.Now:yyyyMMdd}.json");
            if (!File.Exists(copy)) File.Copy(store, copy);
            foreach (var old in Copies(folder).Skip(5)) old.Delete();
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }
    public void Save()
    {
        string temp = store + ".tmp";
        using (var file = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
        {
            JsonSerializer.Serialize(file, this);
            // Reach the disk before replacing the old file, so a power cut keeps one of the two.
            file.Flush(true);
        }
        File.Move(temp, store, true);
    }
    public static Song Local(string path, bool artwork = true)
    {
        var song=new Song { FilePath=Path.GetFullPath(path), Name=Path.GetFileNameWithoutExtension(path),Artist="Z komputera" };
        try
        {
            using var tags=TagLib.File.Create(path);
            song.Name=tags.Tag.Title ?? song.Name;
            song.Artist=tags.Tag.FirstPerformer ?? song.Artist;
            song.Genre=tags.Tag.FirstGenre ?? "";
            song.DurationMs=(long)tags.Properties.Duration.TotalMilliseconds;
            if (!artwork) return song;
            var bytes=tags.Tag.Pictures.FirstOrDefault()?.Data.Data;
            if(bytes is {Length: > 0 and < 12000000})
            {
                string cover=Path.Combine(Folder,Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(bytes))+".art");
                if(!File.Exists(cover)) File.WriteAllBytes(cover,bytes);
                song.Image=cover;
            }
        }
        catch(TagLib.UnsupportedFormatException) { }
        catch(TagLib.CorruptFileException) { }
        return song;
    }
}

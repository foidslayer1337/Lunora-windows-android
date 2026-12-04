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
    [JsonIgnore] public string Key => Id.Length > 0 ? Id : FilePath;
    private bool current;
    [JsonIgnore] public bool Current { get => current; set { if(current==value)return;current=value;PropertyChanged?.Invoke(this,new(nameof(Current))); } }
    private bool playing;
    [JsonIgnore] public bool Playing { get => playing; set { if (playing == value) return; playing = value; PropertyChanged?.Invoke(this,new(nameof(Playing))); } }
    public event PropertyChangedEventHandler? PropertyChanged;
}
public sealed record Missing(string Key,string Name,string Artist,string Id)
{ public override string ToString() => Artist+" — "+Name; }
public sealed class Playlist
{
    public string Name { get; set; } = "";
    public string Spotify { get; set; } = "";
    public bool Shuffle { get; set; }
    public List<Song> Songs { get; set; } = [];
    public List<Missing> Missing { get; set; } = [];
    public override string ToString() => Name;
}
public sealed class Library
{
    public List<Playlist> Playlists { get; set; } = [];
    public Dictionary<string,double[]> Presets { get; set; } = [];
    public bool Eq { get; set; } = true;
    public double[] Gains { get; set; } = new double[6];
    public int Volume { get; set; } = 75;
    public static readonly string Folder = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"Lunora");
    private static string Store => Path.Combine(Folder,"library.json");
    public static Library Open()
    {
        Directory.CreateDirectory(Folder);
        return File.Exists(Store) ? JsonSerializer.Deserialize<Library>(File.ReadAllText(Store)) ?? throw new InvalidDataException("Nie można odczytać biblioteki.") : new();
    }
    public void Save()
    {
        string temp=Store+".tmp";
        File.WriteAllText(temp,JsonSerializer.Serialize(this));
        File.Move(temp,Store,true);
    }
    public static Song Local(string path)
    {
        var song=new Song { FilePath=Path.GetFullPath(path), Name=Path.GetFileNameWithoutExtension(path),Artist="Z komputera" };
        try
        {
            using var tags=TagLib.File.Create(path);
            song.Name=tags.Tag.Title ?? song.Name;
            song.Artist=tags.Tag.FirstPerformer ?? song.Artist;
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
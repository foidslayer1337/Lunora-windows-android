using System.IO;
using System.Windows.Threading;
using LibVLCSharp.Shared;
namespace Lunora;

public sealed class Playback : IDisposable
{
    private readonly Catalog catalog;
    private readonly Dispatcher dispatcher;
    private LibVLC? engine;
    private MediaPlayer? player;
    private bool equalizerApplied;
    private CancellationTokenSource? active, warm;
    private Task<StreamInfo>? prepared;
    private Song? nextSong;
    private DateTime preparedAt;
    private List<Song> queue=[];
    private int index=-1;
    public Playlist? Owner { get; private set; }
    public Song? Current => index>=0 && index<queue.Count ? queue[index] : null;
    public bool CanNext => index+1<queue.Count;
    public bool CanPrev => index>0;
    public bool Playing => player?.IsPlaying==true;
    public long Position => Math.Max(0,player?.Time??0);
    public long Duration => Math.Max(0,player?.Length??0);
    private readonly Library library;
    public event Action? Changed;
    public event Action<string>? Message;
    public Playback(Catalog catalog,Library library,Dispatcher dispatcher)
    {
        this.catalog=catalog;this.library=library;this.dispatcher=dispatcher;

    }
    public void Start(IReadOnlyList<Song> songs,int pos,Playlist? owner)
    {
        if(pos<0||pos>=songs.Count)return;
        Owner=owner;
        if(owner?.Shuffle==true){
            var others=songs.Where((_,i)=>i!=pos).ToArray();Random.Shared.Shuffle(others);
            queue=[songs[pos],..others];Select(0);
        }else{queue=songs.ToList();Select(pos);}
    }
    public void Reorder(Playlist list)
    {
        if(list!=Owner||Current==null)return;
        if(list.Shuffle){var rest=queue.Skip(index+1).ToArray();Random.Shared.Shuffle(rest);queue=[..queue.Take(index+1),..rest];}
        else {int pos=list.Songs.IndexOf(Current);if(pos<0)return;queue=list.Songs.ToList();index=pos;}
        PrepareNext();Changed?.Invoke();
    }
    public void Skip(int step)=>Select(index+step);
    private async void Select(int pos)
    {
        if(pos<0||pos>=queue.Count)return;
        active?.Cancel();active?.Dispose();active=new();
        var ct=active.Token;
        if(Current is {} old)old.Playing=false;
        var song=queue[pos];index=pos;song.Playing=true;
        var prior=player;player=null;prior?.Dispose();
        var useWarm=nextSong==song && prepared!=null && DateTime.UtcNow-preparedAt<TimeSpan.FromMinutes(4);
        var task=useWarm?prepared:null;
        var adopted=useWarm?warm:null;
        if(useWarm){warm=null;prepared=null;nextSong=null;}else DropWarm();
        using var cancelWarm=ct.Register(()=>adopted?.Cancel());
        Changed?.Invoke();Message?.Invoke(song.Id.Length>0?"Łączenie z SoundCloud…":"");
        try{
            StreamInfo info;
            try{info=task!=null?await task:await catalog.Resolve(song,ct);}
            catch when(task!=null && !ct.IsCancellationRequested){info=await catalog.Resolve(song,ct);}
            ct.ThrowIfCancellationRequested();
            if(info.Image.Length>0)song.Image=info.Image;
            if(engine==null){
                Core.Initialize();
                engine=new LibVLC("--no-video","--no-spu","--no-video-title-show","--network-caching=900");
            }
            using var media=song.FilePath.Length>0?new Media(engine,info.Url,FromType.FromPath):new Media(engine,new Uri(info.Url));
            if(info.UserAgent.Length>0)media.AddOption(":http-user-agent="+info.UserAgent);
            if(info.Referer.Length>0)media.AddOption(":http-referrer="+info.Referer);
            var current=new MediaPlayer(engine);
            player=current;equalizerApplied=false;current.Volume=library.Volume;
            void Notify(Action fn)=>dispatcher.BeginInvoke(new Action(()=>{if(player==current)fn();}));
            current.EndReached+=(_,_)=>Notify(()=>{if(CanNext)Skip(1);else{song.Playing=false;Changed?.Invoke();}});
            current.Playing+=(_,_)=>Notify(()=>{song.Playing=true;Changed?.Invoke();});
            current.Paused+=(_,_)=>Notify(()=>Changed?.Invoke());
            current.EncounteredError+=(_,_)=>Notify(()=>{song.Playing=false;Message?.Invoke("Nie udało się odtworzyć nagrania.");Changed?.Invoke();});
            Equalize();
            if(!current.Play(media))throw new IOException("Nie udało się uruchomić odtwarzania.");
            Message?.Invoke("");Changed?.Invoke();PrepareNext();
        }catch(OperationCanceledException) when(ct.IsCancellationRequested){}
        catch(Exception ex){if(!ct.IsCancellationRequested){song.Playing=false;Message?.Invoke(ex.Message);Changed?.Invoke();}}
        finally{cancelWarm.Dispose();adopted?.Dispose();}
    }
    private void DropWarm(){warm?.Cancel();warm?.Dispose();warm=null;prepared=null;nextSong=null;}
    private void PrepareNext()
    {
        DropWarm();
        if(!CanNext||queue[index+1].Id.Length==0)return;
        warm=new();nextSong=queue[index+1];preparedAt=DateTime.UtcNow;
        prepared=catalog.Resolve(nextSong,warm.Token);
        _=prepared.ContinueWith(t=>{_=t.Exception;},TaskContinuationOptions.OnlyOnFaulted);
    }
    public void Toggle()
    {
        if(Current==null)return;
        if(player==null||player.State is VLCState.Ended or VLCState.Error)Select(index);
        else if(player.IsPlaying)player.SetPause(true);else player.SetPause(false);
    }
    public void Seek(long ms){if(player?.IsSeekable==true)player.Time=Math.Clamp(ms,0,Duration);}
    public void SetVolume(int v){library.Volume=v;if(player!=null)player.Volume=v;}
    public static readonly int[] Frequencies=[60,150,400,1000,2400,15000];
    public void Equalize()
    {
        if(player==null)return;
        if(!library.Eq || library.Gains.All(v=>v==0)){
            if(equalizerApplied){using var neutral=new Equalizer();neutral.SetPreamp(0);player.SetEqualizer(neutral);equalizerApplied=false;}
            return;
        }
        using var eq=new Equalizer();
        eq.SetPreamp((float)-Math.Max(0,library.Gains.Max()));
        for(uint i=0;i<eq.BandCount;i++){
            double hz=eq.BandFrequency(i);int hi=Array.FindIndex(Frequencies,x=>x>=hz);
            double gain;
            if(hi<=0)gain=library.Gains[hi==0?0:5];
            else{double mix=Math.Log(hz/Frequencies[hi-1])/Math.Log((double)Frequencies[hi]/Frequencies[hi-1]);gain=library.Gains[hi-1]+mix*(library.Gains[hi]-library.Gains[hi-1]);}
            eq.SetAmp((float)gain,i);
        }
        player.SetEqualizer(eq);
        equalizerApplied=true;
    }
    public void Dispose(){active?.Cancel();DropWarm();var old=player;player=null;old?.Dispose();engine?.Dispose();active?.Dispose();}
}
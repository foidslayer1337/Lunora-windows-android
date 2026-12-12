using System.IO;
using System.Windows.Threading;
using LibVLCSharp.Shared;
namespace Lunora;

public sealed class Playback : IDisposable
{
    private readonly Catalog catalog;
    private readonly Library library;
    private readonly Dispatcher dispatcher;
    internal ListeningStats Stats { get; } = new();
    private readonly Lazy<Task<LibVLC>> engine = new(() => Task.Run(() =>
    {
        Core.Initialize();
        return new LibVLC("--no-video", "--no-spu", "--no-video-title-show", "--network-caching=350",
            "--prefetch-buffer-size=128", "--prefetch-read-size=16384", "--adaptive-maxbuffer=8000");
    }));
    private MediaPlayer? player;
    private Task retiring = Task.CompletedTask;
    private CancellationTokenSource? active, warm;
    private string? warmKey;
    private StreamInfo? warmStream;
    private long warmedAt;
    private Standby? standby;
    private sealed class Standby(string key, StreamInfo stream, MediaPlayer player)
    {
        internal readonly string Key = key;
        internal readonly StreamInfo Stream = stream;
        internal readonly MediaPlayer Player = player;
        internal bool Ready;
    }
    private bool equalizerApplied, started, failed, disposed;
    private List<Song> queue = [];
    private int index = -1;
    public Playlist? Owner { get; private set; }
    public Song? Current { get; private set; }
    public bool CanNext => Current != null && index + 1 < queue.Count;
    public bool CanPrev => index > 0;
    public bool Playing => player?.IsPlaying == true;
    public bool Wanted { get; private set; }
    public bool Seekable => player?.IsSeekable == true && Duration > 0;
    public long Position => Math.Max(0, player?.Time ?? 0);
    public long Duration => Math.Max(0, player?.Length ?? 0);
    public event Action? Changed;
    public event Action<string>? Message;

    public Playback(Catalog catalog, Library library, Dispatcher dispatcher)
    {
        this.catalog = catalog;
        this.library = library;
        this.dispatcher = dispatcher;
    }
    public void Start(IReadOnlyList<Song> songs, int pos, Playlist? owner)
    {
        if (pos < 0 || pos >= songs.Count) return;
        Owner = owner;
        if (owner?.Shuffle == true)
        {
            var rest = songs.Where((_, i) => i != pos).ToArray();
            Random.Shared.Shuffle(rest);
            queue = [songs[pos], ..rest];
            Select(0);
        }
        else { queue = songs.ToList(); Select(pos); }
    }
    public void Reorder(Playlist list)
    {
        if (list != Owner || Current == null) return;
        if (list.Shuffle)
        {
            var rest = queue.Skip(index + 1).ToArray();
            Random.Shared.Shuffle(rest);
            queue = [..queue.Take(index + 1), ..rest];
        }
        else
        {
            int pos = list.Songs.IndexOf(Current);
            if (pos < 0) return;
            queue = list.Songs.ToList();
            index = pos;
        }
        PrepareNext();
        Changed?.Invoke();
    }
    public void Sync(Playlist list)
    {
        if(list!=Owner || Current==null)return;
        var remaining=list.Songs.ToHashSet();
        if(!list.Shuffle && remaining.Contains(Current)){queue=list.Songs.ToList();index=queue.IndexOf(Current);}
        else{
            var prefix=queue.Take(index+1).ToList();
            var tail=queue.Skip(index+1).Where(remaining.Contains).ToList();
            var known=queue.ToHashSet();
            tail.AddRange(list.Songs.Where(s=>!known.Contains(s)));
            queue=[..prefix,..tail];
        }
        PrepareNext();Changed?.Invoke();
    }
    public void Skip(int step) => Select(index + step);
    private void Release(MediaPlayer previous)
    {
        // The native input thread can still be closing its HTTP connection.
        var release = Task.Run(previous.Dispose);
        retiring = retiring.IsCompleted ? release : Task.WhenAll(retiring, release);
    }
    private void RetirePlayer(bool handoff = false)
    {
        if (player is not {} previous) return;
        Stats.Stop();
        player = null;
        if (handoff && previous.IsPlaying) previous.SetPause(true);
        Release(previous);
    }
    private static Media OpenMedia(LibVLC vlc, Song song, StreamInfo info)
    {
        var media = song.FilePath.Length > 0 ? new Media(vlc, info.Url, FromType.FromPath) : new Media(vlc, new Uri(info.Url));
        if (info.UserAgent.Length > 0) media.AddOption(":http-user-agent=" + info.UserAgent);
        if (info.Referer.Length > 0) media.AddOption(":http-referrer=" + info.Referer);
        return media;
    }

    private async void Select(int pos, bool mayRetry = true)
    {
        if (disposed || pos < 0 || pos >= queue.Count) return;
        var song = queue[pos];
        var run = new CancellationTokenSource();
        var ct = run.Token;
        var prepared = standby?.Key == song.Key && standby.Ready && Environment.TickCount64 - warmedAt < 220_000 ? standby : null;
        if (prepared != null) standby = null;
        // Join the lookup before releasing its speculative listener.
        var address = prepared == null ? catalog.Resolve(song, ct) : Task.FromResult(prepared.Stream);
        active?.Cancel(); active?.Dispose(); active = run;
        DropWarm();
        if (Current != null) { Current.Playing = false; Current.Current = false; }
        RetirePlayer(handoff: prepared != null);
        index = pos; Current = song; Wanted = true; failed = started = false; equalizerApplied = false;
        song.Current = true; song.Playing = true;
        var decoder = engine.Value;
        Changed?.Invoke();
        Message?.Invoke(prepared == null && song.Id.Length > 0 ? "Łączenie z SoundCloud…" : "");
        try
        {
            var info = await address;
            ct.ThrowIfCancellationRequested();
            var vlc = await decoder;
            if (prepared == null) await retiring;
            ct.ThrowIfCancellationRequested();
            if (info.Image.Length > 0) song.Image = info.Image;
            var current = prepared?.Player ?? new MediaPlayer(vlc);
            player = current;
            if (prepared == null)
            {
                using var media = OpenMedia(vlc, song, info);
                current.Media = media;
            }
            else started = true;
            current.Volume = library.Volume;
            void Notify(Action fn) => dispatcher.BeginInvoke(new Action(() => { if (!disposed && player == current) fn(); }));
            current.EndReached += (_, _) => Notify(() =>
            {
                Stats.Progress(song, Duration, Environment.TickCount64);
                Stats.Stop();
                if (CanNext) Skip(1);
                else { Wanted = false; song.Playing = false; Changed?.Invoke(); }
            });
            current.Playing += (_, _) => Notify(() =>
            {
                if (!Wanted) current.SetPause(true);
                else { Stats.Resume(Position, Environment.TickCount64); Message?.Invoke(""); PrepareNext(); }
                Changed?.Invoke();
            });
            current.Paused += (_, _) => Notify(() => { Stats.Stop(); Changed?.Invoke(); });
            long length = current.Length;
            if (length > 0 && song.DurationMs == 0) song.DurationMs = length;
            int settled = 0, nearEnd = 0;
            current.LengthChanged += (_, e) =>
            {
                var ms = e.Length;
                Interlocked.Exchange(ref length, ms);
                if (ms > 0) Notify(() => { if (song.DurationMs == 0) song.DurationMs = ms; });
            };
            current.TimeChanged += (_, e) =>
            {
                long at = e.Time, now = Environment.TickCount64;
                Notify(() => { if (Wanted) Stats.Progress(song, at, now); });
                long duration = Interlocked.Read(ref length);
                if (e.Time >= 2500 && Interlocked.Exchange(ref settled, 1) == 0) Notify(PrepareNext);
                if (duration > 0 && duration - e.Time <= 8000 && Interlocked.Exchange(ref nearEnd, 1) == 0) Notify(PrepareNext);
            };
            current.EncounteredError += (_, _) => Notify(() =>
            {
                catalog.Invalidate(song, info);
                if (mayRetry && Wanted && song.Id.Length > 0) Select(index, false);
                else Fail("Nie udało się odtworzyć nagrania.");
            });
            Equalize();
            if (Wanted) StartPrepared();
            Changed?.Invoke();
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { }
        catch (Exception ex) { if (!ct.IsCancellationRequested) Fail(ex.Message); }
    }
    private void Fail(string message)
    {
        Stats.Stop();
        failed = true; Wanted = false;
        DropWarm();
        if (Current != null) Current.Playing = false;
        Message?.Invoke(message);
        Changed?.Invoke();
    }
    private void StartPrepared()
    {
        if (player == null) return;
        if (started) player.SetPause(false);
        else if (!(started = player.Play())) throw new IOException("Nie udało się uruchomić odtwarzania.");
    }
    public void Preview(Song? song) { if (!Wanted) Warm(song); }
    private void PrepareNext() { if (Wanted) Warm(CanNext ? queue[index + 1] : null); }
    private void DropWarm()
    {
        warm?.Cancel();
        warm = null; warmKey = null; warmStream = null;
        DiscardStandby();
    }
    private void DiscardStandby()
    {
        if (standby == null) return;
        var previous = standby;
        standby = null;
        Release(previous.Player);
    }
    private async void PrimeNext(Song song, StreamInfo info)
    {
        if (standby != null || !Wanted || !CanNext || !Playing || Position < 2500 || queue[index + 1].Key != song.Key) return;
        // Only the next queued stream can open, after the listener has stayed on this track.
        // VLC pauses at the start; its regular small input buffers also apply here.
        Standby? slot = null;
        try
        {
            var vlc = await engine.Value;
            using var media = OpenMedia(vlc, song, info);
            media.AddOption(":start-paused");
            slot = standby = new Standby(song.Key, info, new MediaPlayer(vlc));
            void Post(Action fn) => dispatcher.BeginInvoke(new Action(() => { if (!disposed && standby == slot) fn(); }));
            slot.Player.Paused += (_, _) => Post(() => slot.Ready = true);
            slot.Player.EncounteredError += (_, _) => Post(DiscardStandby);
            if (!slot.Player.Play(media)) { DiscardStandby(); return; }
            await Task.Delay(3000);
            if (standby == slot && !slot.Ready) DiscardStandby();
        }
        catch (Exception) { if (slot != null && standby == slot) DiscardStandby(); }
    }
    private async void Warm(Song? song)
    {
        if (disposed) return;
        if (song == null || song.Id.Length == 0) { DropWarm(); return; }
        if (warmKey == song.Key && Environment.TickCount64 - warmedAt < 220_000)
        {
            if (warmStream != null) PrimeNext(song, warmStream);
            return;
        }
        DropWarm();
        var run = new CancellationTokenSource();
        warm = run; warmKey = song.Key; warmedAt = Environment.TickCount64;
        try
        {
            var stream = await catalog.Resolve(song, run.Token);
            if (warm == run) { warmStream = stream; PrimeNext(song, stream); }
        }
        catch (Exception) { if (warm == run) warmKey = null; }
        finally { if (warm == run) warm = null; run.Dispose(); }
    }
    public void SetPlaying(bool play)
    {
        if (Current == null) return;
        if (play && (failed || player?.State == VLCState.Ended)) { Select(index); return; }
        Wanted = play; Current.Playing = play;
        if (!play) { Stats.Stop(); DropWarm(); if (Playing) player!.SetPause(true); Message?.Invoke(""); }
        else { try { StartPrepared(); } catch (Exception ex) { Fail(ex.Message); return; } }
        Changed?.Invoke();
    }
    public void Toggle() => SetPlaying(!Wanted);
    public void Seek(long ms)
    {
        if (!Seekable) return;
        var target = Math.Clamp(ms, 0, Duration);
        if (Wanted) Stats.Resume(target, Environment.TickCount64);
        player!.Time = target;
    }
    public void SetVolume(int v) { library.Volume = Math.Clamp(v, 0, 100); if (player != null) player.Volume = library.Volume; }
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
    public void Dispose()
    {
        disposed = true; active?.Cancel(); DropWarm(); RetirePlayer();
        retiring.GetAwaiter().GetResult();
        if (engine.IsValueCreated && engine.Value.Status != TaskStatus.Faulted) engine.Value.GetAwaiter().GetResult().Dispose();
        active?.Dispose();
    }
}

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
        return new LibVLC(AudioProfile.IsoBands, TrackLevel.Filter, "--no-video", "--no-spu", "--no-video-title-show", "--network-caching=350",
            "--prefetch-buffer-size=128", "--prefetch-read-size=16384", "--adaptive-maxbuffer=8000");
    }));
    private MediaPlayer? player;
    private Task retiring = Task.CompletedTask;
    private CancellationTokenSource? active, warm;
    private string? warmKey;
    private long warmedAt;
    private readonly DispatcherTimer eqTimer = new() { Interval = TimeSpan.FromMilliseconds(16) };
    private readonly double[] liveGains = new double[10];
    private bool started, failed, disposed;
    private List<Song> queue = [];
    private int index = -1;
    public Playlist? Owner { get; private set; }
    public Song? Current { get; private set; }
    public string Format { get; private set; } = "";
    public void SetDataSaver(bool saver)
    {
        library.DataSaver = catalog.DataSaver = saver;
        DropWarm();
        PrepareNext();
    }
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
        catalog.DataSaver = library.DataSaver;
        TrackLevel.SetEnabled(library.Normalize);
        this.library = library;
        library.Volume = Math.Clamp(library.Volume, 0, 100);
        this.dispatcher = dispatcher;
        eqTimer.Tick += (_, _) => ApplyProfile(smooth: true);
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
    private void RetirePlayer()
    {
        eqTimer.Stop();
        if (player is not {} previous) return;
        Stats.Stop();
        player = null;
        // Never start another audio output until Stop has flushed the old one.
        // Closing a network input may block, so do it off the dispatcher.
        retiring = Task.Run(() =>
        {
            try { previous.Stop(); }
            finally { previous.Dispose(); }
        });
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
        // Join the lookup before releasing its speculative listener.
        var address = catalog.Resolve(song, ct);
        active?.Cancel(); active?.Dispose(); active = run;
        DropWarm();
        if (Current != null) { Current.Playing = false; Current.Current = false; }
        RetirePlayer();
        Format = "";
        index = pos; Current = song; Wanted = true; failed = started = false;
        song.Current = true; song.Playing = true;
        var decoder = engine.Value;
        Changed?.Invoke();
        Message?.Invoke(!address.IsCompletedSuccessfully && song.Id.Length > 0 ? "Łączenie z SoundCloud…" : "");
        try
        {
            var info = await address;
            ct.ThrowIfCancellationRequested();
            var vlc = await decoder;
            await retiring;
            ct.ThrowIfCancellationRequested();
            Format = info.Format;
            if (info.Image.Length > 0) song.Image = info.Image;
            using var media = OpenMedia(vlc, song, info);
            var current = new MediaPlayer(vlc);
            player = current;
            current.Media = media;
            current.Volume = library.Volume;
            void Notify(Action fn) => dispatcher.BeginInvoke(new Action(() => { if (!disposed && !ct.IsCancellationRequested && ReferenceEquals(player, current)) fn(); }));
            current.EndReached += (_, _) => Notify(() =>
            {
                Stats.Progress(song, Duration, Environment.TickCount64);
                Stats.Stop();
                if (CanNext) Skip(1);
                else { Wanted = false; song.Playing = false; Changed?.Invoke(); }
            });
            current.Playing += (_, _) => Notify(() =>
            {
                // Some VLC outputs only accept the volume once the device opens.
                if (current.Volume != library.Volume) current.Volume = library.Volume;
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
            ApplyProfile();
            if (Wanted) StartPrepared();
            Changed?.Invoke();
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested) { }
        catch (Exception ex) { if (!ct.IsCancellationRequested) Fail(ex.Message); }
    }
    private void Fail(string message)
    {
        RetirePlayer();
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
        warm = null; warmKey = null;
    }
    private async void Warm(Song? song)
    {
        if (disposed) return;
        if (song == null || song.Id.Length == 0) { DropWarm(); return; }
        if (warmKey == song.Key && Environment.TickCount64 - warmedAt < 220_000) return;
        DropWarm();
        var run = new CancellationTokenSource();
        warm = run; warmKey = song.Key; warmedAt = Environment.TickCount64;
        try
        {
            // Resolve the URL only. Even a start-paused decoder can emit audio.
            await catalog.Resolve(song, run.Token);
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
    public static readonly int[] Frequencies = AudioProfile.Frequencies;
    public void Equalize()
    {
        if (player == null) return;
        if (!Playing) ApplyProfile();
        else if (!eqTimer.IsEnabled) eqTimer.Start();
    }
    private void ApplyProfile(bool smooth = false)
    {
        var targetBands = AudioProfile.Bands(library.ActiveGains, library.Eq);
        bool settled = true;
        for (int i = 0; i < liveGains.Length; ++i)
        {
            double target = targetBands[i];
            double delta = target - liveGains[i];
            if (smooth && Math.Abs(delta) > .1)
            {
                liveGains[i] += .6 * delta;
                settled = false;
            }
            else liveGains[i] = target;
        }
        if (settled || player == null) eqTimer.Stop();
        if (player != null) AudioProfile.ApplyBands(player, liveGains, library.Studio);
    }
    public void Dispose()
    {
        disposed = true; active?.Cancel(); DropWarm(); RetirePlayer();
        retiring.GetAwaiter().GetResult();
        if (engine.IsValueCreated && engine.Value.Status != TaskStatus.Faulted) engine.Value.GetAwaiter().GetResult().Dispose();
        active?.Dispose();
    }
}

using System.Buffers.Binary;
using System.IO;
using System.IO.Pipes;
using System.Security.Principal;
using System.Text;
using System.Text.Json;

namespace Lunora;

// Only talk to the local Discord client. The UI never waits for a pipe.
internal sealed class DiscordPresence(string pipePrefix = "discord-ipc-") : IDisposable
{
    private sealed record Track(string Id, string Title, string Artist, long Start, long End);
    private volatile Track? desired;
    private readonly CancellationTokenSource stop = new();
    private Task? worker;
    internal volatile string Status = "Włącz odtwarzanie";
    internal static bool ValidId(string id) => id.Length is >= 17 and <= 20 && id[0] != '0'
        && id.All(char.IsAsciiDigit) && ulong.TryParse(id, out _);

    internal void Update(string id, string title, string artist, long positionMs, long lengthMs)
    {
        if (!ValidId(id) || string.IsNullOrWhiteSpace(title))
        {
            desired = null;
            return;
        }
        long start = DateTimeOffset.UtcNow.ToUnixTimeSeconds() - Math.Max(0,positionMs)/1000;
        var next = new Track(id, title, artist, start, lengthMs > 0 ? start+lengthMs/1000 : 0);
        var old = desired;
        if (old == null || old.Id != id || old.Title != title || old.Artist != artist ||
            Math.Abs(old.Start-start)>2 || old.End-old.Start != next.End-start && lengthMs>0 ||
            old.End != 0 && next.End == 0) desired = next;
        worker ??= Task.Run(() => Run(stop.Token));
    }

    private async Task Run(CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            if (desired is not {} track)
            {
                Status = "Włącz odtwarzanie";
                await Task.Delay(350,ct);
                continue;
            }
            try
            {
                using var pipe = await Connect(ct);
                await Session(pipe, track.Id, ct);
            }
            catch (Exception ex) when (ex is IOException or InvalidDataException or UnauthorizedAccessException or
                TimeoutException or JsonException or OperationCanceledException or InvalidOperationException)
            {
                if (ct.IsCancellationRequested) return;
                Status = ex is InvalidDataException ? "Sprawdź Application ID" : "Oczekiwanie na Discord";
                for (int n=0; n<20 && desired?.Id==track.Id; n++) await Task.Delay(300,ct);
            }
        }
    }

    private async Task<NamedPipeClientStream> Connect(CancellationToken ct)
    {
        for (int i=0; i<10; i++)
        {
            var pipe = new NamedPipeClientStream(".",pipePrefix+i,PipeDirection.InOut,
                PipeOptions.Asynchronous,TokenImpersonationLevel.Anonymous);
            try { await pipe.ConnectAsync(80,ct); return pipe; }
            catch (Exception e) when (e is TimeoutException or IOException or UnauthorizedAccessException)
            { pipe.Dispose(); }
            catch { pipe.Dispose(); throw; }
        }
        throw new IOException();
    }

    private static async Task Send(Stream pipe, int op, byte[] payload, CancellationToken ct)
    {
        var frame = new byte[8+payload.Length];
        BinaryPrimitives.WriteInt32LittleEndian(frame,op);
        BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(4),payload.Length);
        payload.CopyTo(frame,8);
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(2000);
        await pipe.WriteAsync(frame, limit.Token);
    }

    private static async Task<(int Op, byte[] Body)> Read(Stream pipe, CancellationToken ct)
    {
        byte[] header = new byte[8];
        await pipe.ReadExactlyAsync(header,ct);
        int size = BinaryPrimitives.ReadInt32LittleEndian(header.AsSpan(4));
        if (size is < 0 or > 1048576) throw new IOException();
        byte[] body = new byte[size];
        await pipe.ReadExactlyAsync(body,ct);
        return (BinaryPrimitives.ReadInt32LittleEndian(header),body);
    }

    private static string Clip(string value) =>
        string.Concat(value.Trim().EnumerateRunes().Take(100).Select(r=>r.ToString()));

    private async Task Session(Stream pipe,string id,CancellationToken ct)
    {
        Status = "Łączenie…";
        await Send(pipe,0,JsonSerializer.SerializeToUtf8Bytes(new { v=1, client_id=id }),ct);
        bool ready = false;
        long deadline = Environment.TickCount64 + 5000, nextSend = 0;
        Track? sent = null;
        string? pending = null;
        var receive = Read(pipe,ct);
        while (!ct.IsCancellationRequested)
        {
            var track = desired;
            if (track?.Id != id)
            {
                if (sent != null) await Publish(pipe,null,ct);
                return;
            }
            if (deadline != 0 && Environment.TickCount64 > deadline) throw new TimeoutException();
            if (ready && pending == null && track != sent && Environment.TickCount64 >= nextSend)
            {
                pending = await Publish(pipe,track,ct);
                sent = track;
                nextSend = Environment.TickCount64+1000;
                deadline = Environment.TickCount64+5000;
            }
            if (await Task.WhenAny(receive,Task.Delay(300,ct)) != receive) continue;
            var (op,body) = await receive;
            if (op==3) await Send(pipe,4,body,ct);
            else if (op==2) throw new InvalidDataException();
            else if (op==1)
            {
                using var json = JsonDocument.Parse(body);
                var root = json.RootElement;
                string? evt = root.TryGetProperty("evt",out var e) ? e.GetString() : null;
                if (evt=="ERROR") throw new InvalidDataException();
                if (evt=="READY") { ready=true; deadline=0; }
                if (pending!=null && root.TryGetProperty("nonce",out var n) && n.GetString()==pending)
                {
                    Status = "Połączono";
                    pending=null;
                    deadline=0;
                }
            }
            receive = Read(pipe,ct);
        }
    }

    private static async Task<string> Publish(Stream pipe, Track? track, CancellationToken ct)
    {
        var nonce = Guid.NewGuid().ToString("N");
        Dictionary<string,object>? activity = null;
        if (track != null)
        {
            var times = new Dictionary<string,long> { ["start"]=track.Start };
            if (track.End>track.Start) times["end"]=track.End;
            activity = new() { ["type"]=2, ["details"]=Clip(track.Title), ["timestamps"]=times };
            if (!string.IsNullOrWhiteSpace(track.Artist)) activity["state"]=Clip(track.Artist);
        }
        var packet = new { cmd="SET_ACTIVITY", args=new { pid=Environment.ProcessId,activity },nonce };
        await Send(pipe,1,JsonSerializer.SerializeToUtf8Bytes(packet),ct);
        return nonce;
    }

    public void Dispose()
    {
        desired = null;
        stop.Cancel();
    }
}

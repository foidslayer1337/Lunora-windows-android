using System.Buffers;
using System.IO;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
namespace Lunora;

internal static class Covers
{
    private const int RemoteLimit = 768 * 1024;
    private static int added;
    internal static async Task<string?> FileFor(string source, CancellationToken token)
    {
        if (!Uri.TryCreate(source, UriKind.Absolute, out var url) || url.Scheme != "https")
            return File.Exists(source) && new FileInfo(source).Length <= 12_000_000 ? source : null;
        string folder = Path.Combine(Library.Folder, "covers");
        Directory.CreateDirectory(folder);
        string name = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(source))) + ".img";
        string path = Path.Combine(folder, name);
        if (File.Exists(path)) return path;
        using var response = await Catalog.Http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, token).ConfigureAwait(false);
        response.EnsureSuccessStatusCode();
        if (response.Content.Headers.ContentLength > RemoteLimit) return null;
        string pending = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            using (var input = await response.Content.ReadAsStreamAsync(token).ConfigureAwait(false))
            using (var output = new FileStream(pending, FileMode.CreateNew, FileAccess.Write, FileShare.None, 16384, true))
            {
                var chunk = new byte[16384];
                int n;
                while ((n = await input.ReadAsync(chunk, token).ConfigureAwait(false)) > 0)
                {
                    if (output.Length + n > RemoteLimit) return null;
                    await output.WriteAsync(chunk.AsMemory(0, n), token).ConfigureAwait(false);
                }
            }
            token.ThrowIfCancellationRequested();
            File.Move(pending, path, true);
            // Listing the folder is slow, so tidy up after the first download and then every fiftieth.
            if (Interlocked.Increment(ref added) % 50 == 1) Trim(folder);
            return path;
        }
        finally { File.Delete(pending); }
    }

    private static void Trim(string folder)
    {
        long total = 0;
        foreach (var item in new DirectoryInfo(folder).EnumerateFiles("*.img").OrderByDescending(f => f.LastWriteTimeUtc))
        {
            total += item.Length;
            if (total > 24 * 1024 * 1024)
                try { item.Delete(); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }
    }

    private static readonly Lazy<Dispatcher> painter = new(() =>
    {
        var ready = new TaskCompletionSource<Dispatcher>();
        var thread = new Thread(() => { ready.SetResult(Dispatcher.CurrentDispatcher); Dispatcher.Run(); }, 256 * 1024)
            { IsBackground = true, Name = "Covers" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        return ready.Task.Result;
    });
    /// <summary>Run picture work on one thread. WPF keeps a dispatcher and a window for every thread that touches a bitmap.</summary>
    internal static Task<T> Work<T>(Func<T> job, CancellationToken token = default) =>
        painter.Value.InvokeAsync(job, DispatcherPriority.Normal, token).Task;

    /// <summary>Decode at the size it is shown and keep only the pixels, without the decoder and its source.</summary>
    internal static BitmapSource Decode(string path, int width)
    {
        using var stream = File.OpenRead(path);
        var image = new BitmapImage();
        image.BeginInit();
        image.StreamSource = stream;
        image.CacheOption = BitmapCacheOption.OnLoad;
        image.DecodePixelWidth = width;
        image.EndInit();
        var plain = new FormatConvertedBitmap(image, PixelFormats.Pbgra32, null, 0);
        int stride = plain.PixelWidth * 4;
        var pixels = ArrayPool<byte>.Shared.Rent(stride * plain.PixelHeight);
        try
        {
            plain.CopyPixels(pixels, stride, 0);
            var copy = BitmapSource.Create(plain.PixelWidth, plain.PixelHeight, 96, 96, PixelFormats.Pbgra32, null, pixels, stride);
            copy.Freeze();
            return copy;
        }
        finally { ArrayPool<byte>.Shared.Return(pixels); }
    }
}

using System.IO;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
namespace Lunora;

internal static class Covers
{
    private const int RemoteLimit = 768 * 1024;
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
            long total = 0;
            foreach (var item in new DirectoryInfo(folder).EnumerateFiles("*.img").OrderByDescending(f => f.LastWriteTimeUtc))
            {
                total += item.Length;
                if (total > 8 * 1024 * 1024 && item.FullName != path)
                    try { item.Delete(); } catch (IOException) { }
            }
            return path;
        }
        finally { File.Delete(pending); }
    }
}

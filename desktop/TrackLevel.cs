using System.IO;
using System.Runtime.InteropServices;

namespace Lunora;

internal static class TrackLevel
{
    internal const string Filter = "--audio-visual=lunoralevel";
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void Change(int active);

    // Keep the module loaded for the life of this single-output player so
    // filter recreation on a track switch cannot lose the selected setting.
    private static readonly nint Module = NativeLibrary.Load(Path.Combine(
        AppContext.BaseDirectory, "libvlc", "win-x64", "plugins", "audio_filter",
        "liblunoralevel_plugin.dll"));
    private static readonly Change Set = Marshal.GetDelegateForFunctionPointer<Change>(
        NativeLibrary.GetExport(Module, "lunora_normalize"));
    internal static void SetEnabled(bool active) => Set(active ? 1 : 0);
}

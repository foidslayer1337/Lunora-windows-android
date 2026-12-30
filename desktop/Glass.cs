using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
namespace Lunora;

/// <summary>Appearance settings. Hues are in degrees, the rest in percent.</summary>
public sealed class Look
{
    /// <summary>Take the colour of the backdrop from the current cover.</summary>
    public bool Auto { get; set; } = true;
    public int Accent { get; set; } = 155;
    public int Tint { get; set; } = 190;
    public int Colour { get; set; } = 50;
    public int Light { get; set; } = 50;
    public int Glass { get; set; } = 50;
}

/// <summary>Colours behind and on the glass.</summary>
internal static class Glass
{
    private const int W = 24, H = 16, Scale = 4;
    private static readonly double[] Night = [9, 14, 21];

    internal static Color Shade(double hue, double saturation, double lightness, byte alpha = 255)
    {
        double a = saturation * Math.Min(lightness, 1 - lightness);
        byte Channel(int n)
        {
            double k = (n + ((hue % 360 + 360) % 360) / 30) % 12;
            return (byte)Math.Round(255 * (lightness - a * Math.Max(-1, Math.Min(Math.Min(k - 3, 9 - k), 1))));
        }
        return Color.FromArgb(alpha, Channel(0), Channel(8), Channel(4));
    }

    /// <summary>Blur a cover into 24×16 lights. Safe on a worker thread.</summary>
    internal static double[] Field(string path)
    {
        using var stream = File.OpenRead(path);
        var image = new BitmapImage();
        image.BeginInit();
        image.StreamSource = stream;
        image.CacheOption = BitmapCacheOption.OnLoad;
        image.DecodePixelWidth = W;
        image.DecodePixelHeight = H;
        image.EndInit();
        var pixels = new byte[W * H * 3];
        new FormatConvertedBitmap(image, PixelFormats.Rgb24, null, 0).CopyPixels(pixels, W * 3, 0);
        return Soften(Array.ConvertAll(pixels, p => (double)p));
    }

    /// <summary>The colours of the app icon, or the same scene around a chosen hue.</summary>
    internal static double[] Field(int? hue = null)
    {
        double[] ground = [30, 58, 72], left = [52, 130, 110], right = [40, 76, 160];
        if (hue is {} h)
        {
            static double[] Parts(Color c) => [c.R, c.G, c.B];
            ground = Parts(Shade(h, .42, .2)); left = Parts(Shade(h - 24, .5, .34)); right = Parts(Shade(h + 30, .6, .38));
        }
        var field = new double[W * H * 3];
        for (int i = 0; i < field.Length; i++)
        {
            int c = i % 3, x = i / 3 % W, y = i / 3 / W;
            double a = Math.Max(0, 1 - ((x - 3) * (x - 3) / 110d + (y - 2) * (y - 2) / 60d));
            double b = Math.Max(0, 1 - ((x - 21) * (x - 21) / 130d + (y - 13) * (y - 13) / 70d));
            field[i] = ground[c] + a * left[c] + b * right[c];
        }
        return Soften(field);
    }

    private static double[] Soften(double[] field)
    {
        for (int pass = 0; pass < 6; pass++)
        {
            var next = new double[field.Length];
            for (int i = 0; i < field.Length; i++)
            {
                int c = i % 3, x = i / 3 % W, y = i / 3 / W;
                for (int d = -2; d <= 2; d++)
                {
                    int px = pass % 2 == 0 ? Math.Clamp(x + d, 0, W - 1) : x, py = pass % 2 == 0 ? y : Math.Clamp(y + d, 0, H - 1);
                    next[i] += field[(py * W + px) * 3 + c] / 5;
                }
            }
            field = next;
        }
        return field;
    }

    /// <summary>Turn the lights into the picture behind the glass.</summary>
    internal static BitmapSource Backdrop(double[] field, Look look)
    {
        double vividness = .029 * look.Colour, brightness = .5 + .01 * look.Light;
        var colours = new double[field.Length];
        for (int i = 0; i < field.Length; i += 3)
        {
            double grey = (field[i] + field[i + 1] + field[i + 2]) / 3, peak = 1;
            for (int c = 0; c < 3; c++)
            {
                colours[i + c] = Math.Max(0, grey + vividness * (field[i + c] - grey));
                peak = Math.Max(peak, colours[i + c]);
            }
            // Bright covers are pulled down so white text keeps its contrast.
            double gain = brightness * Math.Min(.62, 74 / peak);
            for (int c = 0; c < 3; c++) colours[i + c] = Night[c] + colours[i + c] * gain;
        }
        const int width = W * Scale, height = H * Scale;
        var pixels = new byte[width * height * 3];
        for (int y = 0; y < height; y++)
            for (int x = 0; x < width; x++)
            {
                double fx = Math.Clamp((x + .5) / Scale - .5, 0, W - 1), fy = Math.Clamp((y + .5) / Scale - .5, 0, H - 1);
                int x0 = (int)fx, y0 = (int)fy, x1 = Math.Min(x0 + 1, W - 1), y1 = Math.Min(y0 + 1, H - 1);
                double u = fx - x0, v = fy - y0;
                for (int c = 0; c < 3; c++)
                {
                    double upper = colours[(y0 * W + x0) * 3 + c] * (1 - u) + colours[(y0 * W + x1) * 3 + c] * u;
                    double lower = colours[(y1 * W + x0) * 3 + c] * (1 - u) + colours[(y1 * W + x1) * 3 + c] * u;
                    pixels[(y * width + x) * 3 + c] = (byte)Math.Min(255, upper * (1 - v) + lower * v + .5);
                }
            }
        var result = BitmapSource.Create(width, height, 96, 96, PixelFormats.Rgb24, null, pixels, width * 3);
        result.Freeze();
        return result;
    }

    /// <summary>Replace the accent and glass brushes. XAML uses them as dynamic resources.</summary>
    internal static void Paint(ResourceDictionary resources, Look look)
    {
        static Brush Frozen(Brush brush) { brush.Freeze(); return brush; }
        static byte Alpha(double a) => (byte)Math.Round(255 * Math.Clamp(a, 0, 1));
        static Brush Sheet(double angle, params (double At, Color Colour)[] stops) =>
            Frozen(new LinearGradientBrush(new GradientStopCollection(stops.Select(s => new GradientStop(s.Colour, s.At))), angle));
        double hue = look.Accent, frost = .4 + .012 * look.Glass;
        Color White(double a) => Color.FromArgb(Alpha(a), 255, 255, 255);
        resources["Mint"] = Frozen(new SolidColorBrush(Shade(hue, 1, .87)));
        resources["Accent"] = Frozen(new SolidColorBrush(Shade(hue, .56, .55)));
        resources["CurrentRow"] = Sheet(10, (0, Shade(hue, 1, .87, 52)), (1, Shade(hue, 1, .87, 14)));
        resources["PrimaryFill"] = Sheet(75, (0, Shade(hue, 1, .96)), (.6, Shade(hue, .78, .82)), (1, Shade(hue, 1, .89)));
        resources["EqualizerFill"] = Sheet(90, (0, Shade(hue, 1, .87, 107)), (1, Shade(hue, 1, .87, 0)));
        resources["GlassFill"] = Sheet(60, (0, White(.16 * frost)), (.45, White(.055 * frost)), (1, White(.1 * frost)));
    }

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

    /// <summary>Dark title bar. Windows 11 also takes the colour of the backdrop below it.</summary>
    internal static void Caption(Window window, Color colour)
    {
        var handle = new WindowInteropHelper(window).Handle;
        if (handle == IntPtr.Zero) return;
        int dark = 1, caption = colour.R | colour.G << 8 | colour.B << 16;
        _ = DwmSetWindowAttribute(handle, 20, ref dark, sizeof(int));
        _ = DwmSetWindowAttribute(handle, 35, ref caption, sizeof(int));
    }
}

/// <summary>Glass that bends and blurs the part of the window it covers.</summary>
public sealed class Lens : Grid
{
    private const double Spread = 40;
    private readonly ImageBrush light = new() { Stretch = Stretch.Fill };
    private readonly VisualBrush view = new() { ViewboxUnits = BrushMappingMode.Absolute, Stretch = Stretch.Fill };
    private readonly BlurEffect blur = new() { RenderingBias = RenderingBias.Performance };
    private readonly Rectangle sheet = new() { Margin = new Thickness(-Spread) };
    private readonly Rectangle shade = new();
    private FrameworkElement? scene;

    public Lens()
    {
        IsHitTestVisible = false;
        Children.Add(new Rectangle { Fill = light });
        sheet.Fill = view;
        sheet.Effect = blur;
        Children.Add(sheet);
        Children.Add(shade);
        SizeChanged += (_, _) => Align();
        IsVisibleChanged += (_, _) => Align();
    }

    internal void Watch(FrameworkElement below)
    {
        scene = below;
        // Without a graphics card every frame of blur is drawn by the processor. Plain tinted glass is kinder.
        if (RenderCapability.Tier >> 16 == 0) Children.Remove(sheet);
        else view.Visual = below;
        below.SizeChanged += (_, _) => Align();
    }

    internal void Paint(ImageSource backdrop, double frost)
    {
        light.ImageSource = backdrop;
        blur.Radius = 4 + 32 * frost;
        shade.Fill = new SolidColorBrush(Color.FromArgb((byte)(255 * (.2 + .6 * frost)), 8, 14, 22));
    }

    internal void Align()
    {
        if (scene == null || ActualWidth < 1 || scene.ActualWidth < 1 || !IsVisible) return;
        var at = TranslatePoint(new Point(), scene);
        double radius = Math.Min(30, ActualHeight / 2);
        Clip = new RectangleGeometry(new Rect(0, 0, ActualWidth, ActualHeight), radius, radius);
        light.Viewbox = Slice(at, ActualWidth, ActualHeight, scene);
        view.Viewbox = new Rect(at.X - Spread, at.Y - Spread, ActualWidth + 2 * Spread, ActualHeight + 2 * Spread);
    }

    internal static Rect Slice(Point at, double width, double height, FrameworkElement whole) =>
        new(at.X / whole.ActualWidth, at.Y / whole.ActualHeight, width / whole.ActualWidth, height / whole.ActualHeight);
}

/// <summary>Small covers for rows and cards. Only what is on screen is decoded, a few recent ones are kept.</summary>
public static class Thumbs
{
    private const int Limit = 64;
    private static readonly Dictionary<string, LinkedListNode<(string Key, Brush Art)>> cache = [];
    private static readonly LinkedList<(string Key, Brush Art)> recent = [];
    private static readonly SemaphoreSlim slots = new(3);

    public static readonly DependencyProperty UrlProperty =
        DependencyProperty.RegisterAttached("Url", typeof(string), typeof(Thumbs), new PropertyMetadata(null, Changed));
    public static readonly DependencyProperty EdgeProperty =
        DependencyProperty.RegisterAttached("Edge", typeof(int), typeof(Thumbs), new PropertyMetadata(96));
    public static string? GetUrl(DependencyObject o) => (string?)o.GetValue(UrlProperty);
    public static void SetUrl(DependencyObject o, string? value) => o.SetValue(UrlProperty, value);
    public static int GetEdge(DependencyObject o) => (int)o.GetValue(EdgeProperty);
    public static void SetEdge(DependencyObject o, int value) => o.SetValue(EdgeProperty, value);

    private static async void Changed(DependencyObject o, DependencyPropertyChangedEventArgs e)
    {
        var target = o is Control ? Control.BackgroundProperty : Border.BackgroundProperty;
        o.ClearValue(target);
        if (e.NewValue is not string { Length: > 0 } url) return;
        int edge = GetEdge(o);
        string key = edge + url;
        if (cache.TryGetValue(key, out var hit))
        {
            recent.Remove(hit);
            recent.AddFirst(hit);
            o.SetValue(target, hit.Value.Art);
            return;
        }
        await slots.WaitAsync();
        try
        {
            // The row may already show another song after a fast scroll.
            if (GetUrl(o) != url) return;
            if (!cache.TryGetValue(key, out hit))
            {
                var file = await Covers.FileFor(Catalog.CoverUrl(url, edge <= 100 ? "large" : "t300x300"), CancellationToken.None);
                if (file == null) return;
                var bitmap = await Covers.Work(() => Covers.Decode(file, edge));
                var art = new ImageBrush(bitmap) { Stretch = Stretch.UniformToFill };
                art.Freeze();
                if (!cache.TryGetValue(key, out hit)) cache[key] = hit = recent.AddFirst((key, art));
                if (recent.Count > Limit) { cache.Remove(recent.Last!.Value.Key); recent.RemoveLast(); }
            }
            if (GetUrl(o) == url) o.SetValue(target, hit.Value.Art);
        }
        catch (Exception ex) when (ex is IOException or NotSupportedException or FormatException or OperationCanceledException
            or System.Net.Http.HttpRequestException or UnauthorizedAccessException or COMException or ArgumentException) { }
        finally { slots.Release(); }
    }
}

/// <summary>Leaves room under the last row, so the floating player never covers it.</summary>
public sealed class LastRowMargin : IMultiValueConverter
{
    public object Convert(object[] values, Type type, object parameter, CultureInfo culture) =>
        values is [int index, int count] && index == count - 1 ? new Thickness(0, 0, 0, 122) : new Thickness();
    public object[] ConvertBack(object value, Type[] types, object parameter, CultureInfo culture) => throw new NotSupportedException();
}

using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Bookshelf.Services;

internal static class Covers
{
    public const long MaxBytes = 20 * 1024 * 1024;

    private const long MaxPixels = 40_000_000;

    private const int MaxCached = 400;
    private static readonly Dictionary<(string Path, int Width), ImageSource> Cache = new();

    public static async Task<ImageSource?> LoadAsync(string? path, int width)
    {
        if (string.IsNullOrEmpty(path)) return null;
        if (Cache.TryGetValue((path, width), out var cached)) return cached;

        var bytes = await Task.Run(() => Read(path));
        if (bytes is null) return null;
        var image = await DecodeAsync(bytes, width);
        if (image is null) return null;
        if (Cache.Count >= MaxCached) Cache.Clear();
        Cache[(path, width)] = image;
        return image;
    }

    public static Task<ImageSource?> FromBytesAsync(byte[] bytes, int width) => DecodeAsync(bytes, width);

    public static async Task<ImageSource?> PickedAsync(string path, int width)
    {
        var bytes = await Task.Run(() => Read(path));
        return bytes is null ? null : await DecodeAsync(bytes, width);
    }

    private static async Task<ImageSource?> DecodeAsync(byte[] bytes, int width)
    {
        try
        {
            using var stream = new InMemoryRandomAccessStream();
            await stream.WriteAsync(bytes.AsBuffer());
            stream.Seek(0);
            var image = new BitmapImage { DecodePixelWidth = width, DecodePixelType = DecodePixelType.Logical };
            await image.SetSourceAsync(stream);
            return image;
        }
        catch (Exception e)
        {
            StartupLog.Step($"Couldn't show a cover: {e.Message}");
            return null;
        }
    }

    private static byte[]? Read(string path)
    {
        try
        {
            var file = new FileInfo(path);
            if (!file.Exists || file.Length == 0 || file.Length > MaxBytes) return null;
            var bytes = File.ReadAllBytes(path);
            using var stream = new InMemoryRandomAccessStream();
            stream.WriteAsync(bytes.AsBuffer()).AsTask().GetAwaiter().GetResult();
            stream.Seek(0);
            var decoder = BitmapDecoder.CreateAsync(stream).AsTask().GetAwaiter().GetResult();
            return (long)decoder.PixelWidth * decoder.PixelHeight <= MaxPixels ? bytes : null;
        }
        catch (Exception)
        {
            return null;
        }
    }
}

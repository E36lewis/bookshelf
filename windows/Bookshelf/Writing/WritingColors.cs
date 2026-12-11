using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.UI;
using Windows.UI.ViewManagement;

namespace Bookshelf.Writing;

internal sealed record WritingColors(Color Ink, Color Syntax, Color Quote, Color CodeBackground, Color Dim, Color Background)
{
    private static readonly Color LightInk = Color.FromArgb(0xE4, 0, 0, 0);
    private static readonly Color LightPage = Color.FromArgb(0xFF, 0xFF, 0xFF, 0xFF);
    private static readonly Color DarkInk = Color.FromArgb(0xFF, 0xFF, 0xFF, 0xFF);
    private static readonly Color DarkPage = Color.FromArgb(0xFF, 0x1C, 0x22, 0x2C);
    private const string PageBrushKey = "JournalCardBrush";

    public static bool HighContrast => new AccessibilitySettings().HighContrast;

    public static WritingColors For(FrameworkElement editor)
    {
        if (HighContrast)
        {
            var text = SystemColor("SystemColorWindowTextColor", Microsoft.UI.Colors.Black);
            var gray = SystemColor("SystemColorGrayTextColor", text);
            var window = SystemColor("SystemColorWindowColor", Microsoft.UI.Colors.White);
            return new WritingColors(text, text, text, window, gray, window);
        }
        var dark = editor.ActualTheme == ElementTheme.Dark;
        var page = Page(dark);
        var ink = Mix(dark ? DarkInk : LightInk, page, (dark ? DarkInk : LightInk).A / 255.0);
        return new WritingColors(
            ink, Mix(ink, page, 0.38), Mix(ink, page, 0.72), Mix(ink, page, 0.09), Mix(ink, page, 0.28), Microsoft.UI.Colors.Transparent);
    }

    public static Color Mix(Color ink, Color page, double share)
    {
        byte Channel(byte i, byte p) => (byte)Math.Round(p + (i - p) * Math.Clamp(share, 0, 1));
        return Color.FromArgb(0xFF, Channel(ink.R, page.R), Channel(ink.G, page.G), Channel(ink.B, page.B));
    }

    private static Color Page(bool dark) =>
        Application.Current.Resources.ThemeDictionaries.TryGetValue(dark ? "Default" : "Light", out var found)
            && found is ResourceDictionary theme
            && theme.TryGetValue(PageBrushKey, out var brush)
            && brush is SolidColorBrush solid
            ? solid.Color
            : dark ? DarkPage : LightPage;

    private static Color SystemColor(string key, Color fallback) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Color color ? color : fallback;
}

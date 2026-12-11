using Bookshelf.Ffi;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.UI;
using Windows.UI.ViewManagement;

namespace Bookshelf.Services;

internal static class Look
{
    private const string FontFolder = "Assets/Fonts";
    private const string SerifFile = "SourceSerif4-Regular.ttf";
    private const string SerifName = "Source Serif 4";
    private const string DuoFile = "iAWriterDuoS-Regular.ttf";
    private const string DuoName = "iA Writer Duo S";

    public static FontFamily Serif { get; private set; } = new("Georgia");

    public static FontFamily Duo { get; private set; } = new("Cascadia Mono, Consolas");

    public static readonly FontFamily Sans = new("Segoe UI Variable Text, Segoe UI");

    public static readonly FontFamily SansDisplay = new("Segoe UI Variable Display, Segoe UI");

    public static readonly FontFamily Mono = new("Cascadia Mono, Consolas");

    public static FontFamily Heading { get; private set; } = SansDisplay;

    public static FontFamily Reading { get; private set; } = Sans;

    public static FontFamily Writing { get; private set; } = Mono;

    public static ProfileSettings? Current { get; private set; }

    public static void LoadFonts()
    {
        var folder = Path.Combine(AppContext.BaseDirectory, "Assets", "Fonts");
        var missing = new FontFamily($"ms-appx:///{FontFolder}/missing.ttf#Missing Font");
        Serif = Pick(SerifFile, SerifName, folder, missing) ?? new FontFamily("Georgia");
        Duo = Pick(DuoFile, DuoName, folder, missing) ?? Mono;
    }

    private static FontFamily? Pick(string file, string name, string folder, FontFamily missing)
    {
        var path = Path.Combine(folder, file);
        if (!File.Exists(path))
        {
            StartupLog.Step($"Fonts: {file} isn't in {folder}");
            return null;
        }
        var fallback = Width(missing);
        var candidates = new[]
        {
            $"ms-appx:///{FontFolder}/{file}#{name}",
            $"{path}#{name}",
            $"{new Uri(path).AbsoluteUri}#{name}",
        };
        foreach (var source in candidates)
        {
            var family = new FontFamily(source);
            var width = Width(family);
            if (Math.Abs(width - fallback) > 1.5)
            {
                StartupLog.Step($"Fonts: {name} loads from {source.Split('#')[0]} ({width:F0} px, not {fallback:F0})");
                return family;
            }
        }
        StartupLog.Step($"Fonts: {name} didn't load ({fallback:F0} px each way); using a system font");
        return null;
    }

    private static double Width(FontFamily family)
    {
        var probe = new TextBlock { FontFamily = family, FontSize = 40, Text = "iiiiiiiiiiWWWWW" };
        probe.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        return probe.DesiredSize.Width;
    }

    public static void Apply(ProfileSettings? settings, FrameworkElement root, AppWindow window)
    {
        Current = settings;
        Heading = settings?.HeadingFont == HeadingFont.Sans ? SansDisplay : Serif;
        Reading = settings?.HeadingFont == HeadingFont.Sans ? Sans : Serif;
        Writing = settings?.WritingFont switch
        {
            WritingFont.Serif => Serif,
            WritingFont.Sans => Sans,
            WritingFont.Mono => Mono,
            _ => Duo,
        };

        var theme = settings?.Theme switch
        {
            Theme.Light => ElementTheme.Light,
            Theme.Dark => ElementTheme.Dark,
            _ => ElementTheme.Default,
        };
        window.TitleBar.PreferredTheme = theme switch
        {
            ElementTheme.Light => TitleBarTheme.Light,
            ElementTheme.Dark => TitleBarTheme.Dark,
            _ => TitleBarTheme.UseDefaultAppMode,
        };

        var accentChanged = SetAccent(settings?.Accent ?? BookshelfFfiMethods.Accents()[0].Hex);
        var headingChanged = SetHeadingFont(Heading);
        if ((accentChanged || headingChanged) && root.RequestedTheme == theme)
        {
            root.RequestedTheme = root.ActualTheme == ElementTheme.Dark ? ElementTheme.Light : ElementTheme.Dark;
        }
        root.RequestedTheme = theme;
    }

    private static bool SetHeadingFont(FontFamily font)
    {
        var resources = Application.Current.Resources;
        if (resources.TryGetValue(HeadingFontKey, out var current) && ReferenceEquals(current, font)) return false;
        resources[HeadingFontKey] = font;
        return true;
    }

    private const string HeadingFontKey = "JournalHeadingFont";

    private static string? _accent;

    private static bool SetAccent(string hex)
    {
        if (new AccessibilitySettings().HighContrast)
        {
            if (_accent is null) return false;
            foreach (var key in AccentKeys) Application.Current.Resources.Remove(key);
            _accent = null;
            return true;
        }
        if (string.Equals(_accent, hex, StringComparison.OrdinalIgnoreCase)) return false;
        var p = BookshelfFfiMethods.AccentColors(hex, false);
        var colors = new[] { p.Bg, p.Light1, p.Light2, p.Light3, p.Dark1, p.Dark2, p.Dark3 };
        for (var i = 0; i < AccentKeys.Length; i++)
        {
            if (ParseColor(colors[i]) is { } color) Application.Current.Resources[AccentKeys[i]] = color;
        }
        var dark = BookshelfFfiMethods.AccentColors(hex, true);
        foreach (var (theme, text) in new[] { ("Light", p.Text), ("Default", dark.Text) })
        {
            SetBrush(theme, "JournalAccentTextBrush", text);
            SetBrush(theme, "JournalAccentFillBrush", p.Text);
            SetBrush(theme, "JournalOnAccentBrush", p.Fg);
        }
        _accent = hex;
        return true;
    }

    private static void SetBrush(string theme, string key, string hex)
    {
        if (Application.Current.Resources.ThemeDictionaries.TryGetValue(theme, out var found)
            && found is ResourceDictionary dictionary
            && dictionary.TryGetValue(key, out var brush)
            && brush is SolidColorBrush solid
            && ParseColor(hex) is { } color)
        {
            solid.Color = color;
        }
    }

    private static readonly string[] AccentKeys =
    [
        "SystemAccentColor",
        "SystemAccentColorLight1", "SystemAccentColorLight2", "SystemAccentColorLight3",
        "SystemAccentColorDark1", "SystemAccentColorDark2", "SystemAccentColorDark3",
    ];

    public static Color? ParseColor(string hex)
    {
        if (hex.Length != 7 || hex[0] != '#') return null;
        if (!uint.TryParse(hex.AsSpan(1), System.Globalization.NumberStyles.HexNumber, null, out var rgb)) return null;
        return Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
    }

    public static string ToHex(Color c) => $"#{c.R:x2}{c.G:x2}{c.B:x2}";
}

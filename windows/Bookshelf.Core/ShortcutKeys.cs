using Bookshelf.Ffi;

namespace Bookshelf.Core;

public static class ShortcutKeys
{
    public static class Titles
    {
        public const string Reading = "Reading";
        public const string Finished = "Finished";
        public const string Eventually = "Eventually";
        public const string AddBook = "Add a book";
        public const string Search = "Search your shelves";
        public const string Settings = "Settings";
        public const string Write = "Write or edit your summary";
        public const string Read = "Read your summary";
        public const string Save = "Save now (it also saves as you type)";
        public const string Bold = "Bold";
        public const string Italic = "Italic";
        public const string Link = "Link";
        public const string FocusMode = "Focus mode";
        public const string FullScreen = "Full screen";
        public const string LeaveFullScreen = "Leave full screen";
        public const string Manual = "User manual";
        public const string Shortcuts = "Keyboard shortcuts";

        public static readonly string[] All =
        [
            Reading, Finished, Eventually, AddBook, Search, Settings, Write, Read, Save,
            Bold, Italic, Link, FocusMode, FullScreen, LeaveFullScreen, Manual, Shortcuts,
        ];
    }

    private static readonly Lazy<Shortcut[]> Table =
        new(() => BookshelfFfiMethods.Shortcuts(Platform.Windows).SelectMany(g => g.Items).ToArray());

    public static KeyCombo? Find(string title) => FindAll(title).FirstOrDefault();

    public static IReadOnlyList<KeyCombo> FindAll(string title) =>
        Table.Value
            .Where(s => s.Title == title)
            .SelectMany(s => s.Also.Prepend(s.Accel))
            .OfType<Accel.Keys>()
            .Select(k => k.Combo)
            .Distinct()
            .ToList();

    public static string? Labels(params string[] titles)
    {
        var labels = titles.SelectMany(FindAll).Select(Label).Distinct().ToList();
        return labels.Count switch
        {
            0 => null,
            1 => labels[0],
            _ => $"{string.Join(", ", labels.Take(labels.Count - 1))} or {labels[^1]}",
        };
    }

    public static IReadOnlyList<string> Keys(KeyCombo combo)
    {
        var keys = new List<string>();
        if (combo.Control) keys.Add("Ctrl");
        if (combo.Shift) keys.Add("Shift");
        keys.Add(KeyName(combo.Key));
        return keys;
    }

    public static string Label(KeyCombo combo) => string.Join("+", Keys(combo));

    public static string KeyName(ShortcutKey key) => key switch
    {
        ShortcutKey.Character c => c.Text.ToUpperInvariant(),
        ShortcutKey.Return => "Enter",
        ShortcutKey.Escape => "Esc",
        ShortcutKey.Function f => $"F{f.Number}",
        _ => "?",
    };

    public static (int Code, bool ImpliedShift)? VirtualKey(ShortcutKey key)
    {
        switch (key)
        {
            case ShortcutKey.Return:
                return (0x0D, false);
            case ShortcutKey.Escape:
                return (0x1B, false);
            case ShortcutKey.Function { Number: >= 1 and <= 24 } f:
                return (0x70 + f.Number - 1, false);
            case ShortcutKey.Character { Text.Length: 1 } c:
                var ch = c.Text[0];
                if (ch is >= 'a' and <= 'z') return (char.ToUpperInvariant(ch), false);
                if (ch is >= 'A' and <= 'Z' or >= '0' and <= '9') return (ch, false);
                return ch switch
                {
                    ',' => (0xBC, false),
                    '.' => (0xBE, false),
                    '-' => (0xBD, false),
                    '/' => (0xBF, false),
                    '?' => (0xBF, true),
                    _ => null,
                };
            default:
                return null;
        }
    }
}

namespace Bookshelf.Core.Editing;

public readonly record struct TextChange(int Start, int OldEnd, int NewEnd)
{
    public bool IsEmpty => OldEnd == Start && NewEnd == Start;

    public int Growth => NewEnd - OldEnd;
}

public static class TextDiff
{
    public static TextChange Between(string before, string after)
    {
        var max = Math.Min(before.Length, after.Length);
        var prefix = 0;
        while (prefix < max && before[prefix] == after[prefix]) prefix++;
        if (prefix > 0 && char.IsHighSurrogate(before[prefix - 1])) prefix--;
        var suffix = 0;
        while (suffix < max - prefix && before[before.Length - 1 - suffix] == after[after.Length - 1 - suffix])
            suffix++;
        if (suffix > 0 && char.IsLowSurrogate(before[before.Length - suffix])) suffix--;
        return new TextChange(prefix, before.Length - suffix, after.Length - suffix);
    }

    public static (TextChange Change, string Inserted) Narrow(string text, int start, int end, string replacement)
    {
        start = Math.Clamp(start, 0, text.Length);
        end = Math.Clamp(end, start, text.Length);
        var inner = Between(text.Substring(start, end - start), replacement);
        var change = new TextChange(start + inner.Start, start + inner.OldEnd, start + inner.NewEnd);
        return (change, replacement.Substring(inner.Start, inner.NewEnd - inner.Start));
    }

    public static (int Start, int End) Moved((int Start, int End) range, TextChange change)
    {
        if (range.End < change.Start) return range;
        if (range.Start > change.OldEnd) return (range.Start + change.Growth, range.End + change.Growth);
        var start = Math.Min(range.Start, change.Start);
        var end = Math.Max(range.End + change.Growth, change.NewEnd);
        return (start, Math.Max(start, end));
    }

    public static (int Start, int End) WholeLines(string text, int start, int end)
    {
        start = Math.Clamp(start, 0, text.Length);
        end = Math.Clamp(end, start, text.Length);
        var lineStart = start == 0 ? 0 : text.LastIndexOf('\n', start - 1) + 1;
        var lineEnd = text.IndexOf('\n', end);
        return (lineStart, lineEnd < 0 ? text.Length : lineEnd);
    }
}

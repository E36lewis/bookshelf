namespace Bookshelf.Core.Editing;

public sealed class PendingLines
{
    private readonly List<(int Start, int End)> _ranges = [];

    public bool IsEmpty => _ranges.Count == 0;

    public void Add(int start, int end)
    {
        if (end > start) _ranges.Add((start, end));
    }

    public void Clear() => _ranges.Clear();

    public void Shift(TextChange change, int length)
    {
        for (var i = _ranges.Count - 1; i >= 0; i--)
        {
            var (start, end) = TextDiff.Moved(_ranges[i], change);
            start = Math.Clamp(start, 0, length);
            end = Math.Clamp(end, start, length);
            if (end > start) _ranges[i] = (start, end);
            else _ranges.RemoveAt(i);
        }
    }

    public (int Start, int End)? Take(string text, int maxLines)
    {
        while (_ranges.Count > 0)
        {
            var (start, end) = _ranges[0];
            start = Math.Clamp(start, 0, text.Length);
            end = Math.Clamp(end, start, text.Length);
            if (end <= start)
            {
                _ranges.RemoveAt(0);
                continue;
            }
            start = start == 0 ? 0 : text.LastIndexOf('\n', start - 1) + 1;
            var lineEnd = start;
            var next = start;
            for (var lines = 0; lines < Math.Max(1, maxLines) && next < end; lines++)
            {
                var newline = text.IndexOf('\n', next);
                lineEnd = newline < 0 ? text.Length : newline;
                next = newline < 0 ? text.Length : newline + 1;
            }
            if (next >= end) _ranges.RemoveAt(0);
            else _ranges[0] = (next, end);
            return (start, lineEnd);
        }
        return null;
    }

    public static (int Start, int End) Around(string text, int at, int lines)
    {
        var (start, end) = TextDiff.WholeLines(text, at, at);
        for (var i = 0; i < lines && start > 0; i++) start = start == 1 ? 0 : text.LastIndexOf('\n', start - 2) + 1;
        for (var i = 0; i < lines && end < text.Length; i++)
        {
            var newline = text.IndexOf('\n', end + 1);
            end = newline < 0 ? text.Length : newline;
        }
        return (start, end);
    }

    public static int LineCount(string text, int start, int end) =>
        end <= start ? 1 : text.AsSpan(start, end - start).Count('\n') + 1;
}

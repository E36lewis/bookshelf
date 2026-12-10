namespace Bookshelf.Core.Editing;

public static class SentenceBounds
{
    public static (int Start, int End) Around(string text, int caret)
    {
        caret = Math.Clamp(caret, 0, text.Length);
        var (lineStart, lineEnd) = TextDiff.WholeLines(text, caret, caret);
        var start = lineStart;
        var i = lineStart;
        while (i < lineEnd)
        {
            if (!IsTerminator(text[i]))
            {
                i++;
                continue;
            }
            var end = i + 1;
            while (end < lineEnd && IsClosing(text[end])) end++;
            if (end < lineEnd && !char.IsWhiteSpace(text[end]))
            {
                i = end;
                continue;
            }
            var next = end;
            while (next < lineEnd && char.IsWhiteSpace(text[next])) next++;
            if (caret < next || next == lineEnd)
            {
                return (start, end);
            }
            start = next;
            i = next;
        }
        return (start, TrimEnd(text, start, lineEnd));
    }

    private static int TrimEnd(string text, int start, int end)
    {
        while (end > start && char.IsWhiteSpace(text[end - 1])) end--;
        return end;
    }

    private static bool IsTerminator(char c) => c is '.' or '!' or '?' or '…' or '。' or '！' or '？';

    private static bool IsClosing(char c) =>
        c is '"' or '\'' or ')' or ']' or '”' or '’' or '»' or '*' or '_' or '`' or '~';
}

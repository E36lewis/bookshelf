using System.Globalization;
using System.Text;

namespace Bookshelf.Core.Editing;

public static class WordBounds
{
    public static (int Start, int End) Around(string text, int caret)
    {
        caret = Math.Clamp(caret, 0, text.Length);
        if (caret > 0 && caret < text.Length && char.IsLowSurrogate(text[caret]) && char.IsHighSurrogate(text[caret - 1]))
        {
            caret--;
        }
        var start = caret;
        while (start > 0 && IsWordAt(text, Previous(text, start))) start = Previous(text, start);
        var end = caret;
        while (end < text.Length && IsWordAt(text, end)) end = Next(text, end);
        return (start, end);
    }

    private static bool IsWordAt(string text, int i)
    {
        if (i < 0 || i >= text.Length) return false;
        if (IsWordCharacter(text, i)) return true;
        return text[i] is '\'' or '’'
            && i > 0 && IsWordCharacter(text, Previous(text, i))
            && i + 1 < text.Length && IsWordCharacter(text, i + 1);
    }

    private static bool IsWordCharacter(string text, int i)
    {
        if (!Rune.TryGetRuneAt(text, i, out var rune)) return false;
        return Rune.IsLetterOrDigit(rune) || Rune.GetUnicodeCategory(rune) is
            UnicodeCategory.NonSpacingMark or UnicodeCategory.SpacingCombiningMark or
            UnicodeCategory.EnclosingMark or UnicodeCategory.ConnectorPunctuation;
    }

    private static int Previous(string text, int i) =>
        i >= 2 && char.IsLowSurrogate(text[i - 1]) && char.IsHighSurrogate(text[i - 2]) ? i - 2 : i - 1;

    private static int Next(string text, int i) =>
        i + 1 < text.Length && char.IsHighSurrogate(text[i]) && char.IsLowSurrogate(text[i + 1]) ? i + 2 : i + 1;
}

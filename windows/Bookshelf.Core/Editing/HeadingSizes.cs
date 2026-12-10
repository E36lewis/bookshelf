namespace Bookshelf.Core.Editing;

public static class HeadingSizes
{
    public static int Level(string text, int start, int end)
    {
        end = Math.Min(end, text.Length);
        var i = Math.Max(start, 0);
        while (i < end && text[i] == ' ') i++;
        var level = 0;
        while (i < end && text[i] == '#' && level < 6)
        {
            level++;
            i++;
        }
        return Math.Max(level, 1);
    }

    public static float Scale(int level) => level switch
    {
        1 => 1.4f,
        2 => 1.22f,
        3 => 1.1f,
        _ => 1f,
    };
}

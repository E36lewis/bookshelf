using Bookshelf.Ffi;

namespace Bookshelf.Core.Editing;

public static class ListKeys
{
    public static FormatResult? Apply(string text, int selStart, int selEnd, ListKey key) =>
        CoreValues.ListKeyEdit(text, selStart, selEnd, key) is { } edit ? FormatCommands.Result(text, edit) : null;

    public static bool ChangesNothing(FormatResult result) =>
        result.Change.Start == result.Change.OldEnd && result.Inserted.Length == 0;
}

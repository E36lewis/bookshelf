using System.Globalization;
using Bookshelf.Ffi;

namespace Bookshelf.Core;

public static class JournalDate
{
    private const string Format = "yyyy-MM-dd";

    public static string ToText(DateOnly day) => day.ToString(Format, CultureInfo.InvariantCulture);

    public static string? ToText(DateOnly? day) => day is { } d ? ToText(d) : null;

    public static DateOnly? Parse(string? text) =>
        DateOnly.TryParseExact(text, Format, CultureInfo.InvariantCulture, DateTimeStyles.None, out var day)
            ? day
            : null;

    public static DateTimeOffset FromUnixMilliseconds(long ms) => DateTimeOffset.FromUnixTimeMilliseconds(ms);
}

public static class CoreValues
{
    public static string UserMessage(this CoreException e) => e switch
    {
        CoreException.Database x => x.message,
        CoreException.Network x => x.message,
        CoreException.Io x => x.message,
        CoreException.NotFound x => x.message,
        CoreException.Invalid x => x.message,
        CoreException.NewerJournal x => x.message,
        _ => e.Message,
    };

    public static DateOnly? StartedDate(this EntryDetail e) => JournalDate.Parse(e.Started);

    public static DateOnly? FinishedDate(this EntryDetail e) => JournalDate.Parse(e.Finished);

    public static DateTimeOffset CreatedAt(this EntryDetail e) => JournalDate.FromUnixMilliseconds(e.CreatedAtMs);

    public static DateTimeOffset UpdatedAt(this EntryDetail e) => JournalDate.FromUnixMilliseconds(e.UpdatedAtMs);

    public static TextEdit? FormatEdit(string text, int selStart, int selEnd, FormatAction action) =>
        BookshelfFfiMethods.FormatEdit(text, (uint)Math.Max(selStart, 0), (uint)Math.Max(selEnd, 0), action);

    public static TextEdit? ListKeyEdit(string text, int selStart, int selEnd, ListKey key) =>
        BookshelfFfiMethods.ListKeyEdit(text, (uint)Math.Max(selStart, 0), (uint)Math.Max(selEnd, 0), key);
}

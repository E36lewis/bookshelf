using System.Globalization;
using Bookshelf.Ffi;

namespace Bookshelf.Core;

public static class ShelfText
{
    public static readonly Shelf[] All = [Shelf.Reading, Shelf.Finished, Shelf.Eventually];

    public static string Name(Shelf shelf) => shelf switch
    {
        Shelf.Reading => "Reading",
        Shelf.Finished => "Finished",
        _ => "Eventually",
    };

    public static string Heading(Shelf shelf) => shelf switch
    {
        Shelf.Reading => "Reading now",
        Shelf.Finished => "Finished",
        _ => "Someday",
    };

    public static string Empty(Shelf shelf) => shelf switch
    {
        Shelf.Reading => "Books you've started will live here.",
        Shelf.Finished => "Every book you finish gets its own page here.",
        _ => "Books you want to read someday wait here.",
    };

    public static string NoMatches(string query) => $"Nothing on this shelf matches “{query.Trim()}”.";

    public static string Matches(int count) => count == 1 ? "1 match" : $"{count:N0} matches";
}

public static class ReadingDates
{
    public static string? DaysText(long? days) => days switch
    {
        null => null,
        0 => "Finished the same day",
        1 => "Finished in 1 day",
        var n => $"Finished in {n:N0} days",
    };

    public static bool CanStart(DateOnly day, DateOnly? finished) => finished is not { } f || day <= f;

    public static bool CanFinish(DateOnly day, DateOnly? started) => started is not { } s || day >= s;

    public static string Format(DateOnly day, DateFormat format) => day.ToString(format switch
    {
        DateFormat.MonthDayYear => "MM'/'dd'/'yyyy",
        DateFormat.DayMonthYear => "dd'/'MM'/'yyyy",
        DateFormat.YearMonthDay => "yyyy'-'MM'-'dd",
        _ => "MMM d, yyyy",
    }, CultureInfo.InvariantCulture);

    public static string PickerPattern(DateFormat format) => format switch
    {
        DateFormat.MonthDayYear => "{month.integer(2)}/{day.integer(2)}/{year.full}",
        DateFormat.DayMonthYear => "{day.integer(2)}/{month.integer(2)}/{year.full}",
        DateFormat.YearMonthDay => "{year.full}-{month.integer(2)}-{day.integer(2)}",
        _ => "{month.abbreviated} {day.integer}, {year.full}",
    };
}

public static class SearchText
{
    public static string Byline(SearchResult result) =>
        string.Join(" · ", new[] { result.Author, result.PublishedDate }.Where(s => !string.IsNullOrWhiteSpace(s)));

    public static string Details(BookInfo book) =>
        string.Join(" · ", new[]
        {
            book.Publisher,
            book.PublishedDate,
            book.PageCount is { } n && n > 0 ? $"{n:N0} pages" : null,
        }.Where(s => !string.IsNullOrWhiteSpace(s)));
}

public static class WriterText
{
    public static string Words(uint words) =>
        words == 1 ? "1 word" : string.Format(CultureInfo.CurrentCulture, "{0:N0} words", words);

    public static string Status(uint words, bool saved) => $"{Words(words)} · {(saved ? "Saved" : "Saving…")}";

    public static string NotSaved(string reason) => $"Not saved: {reason}";

    public static string FocusTooltip(string? key) =>
        $"Focus mode{(key is null ? "" : $" ({key})")}: dim everything except the sentence you're writing";
}

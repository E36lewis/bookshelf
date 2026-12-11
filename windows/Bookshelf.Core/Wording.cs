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
        string.Join(" · ", new[]
        {
            result.Author,
            result.PublishedDate,
            string.IsNullOrWhiteSpace(result.Isbn) ? null : $"ISBN {result.Isbn.Trim()}",
        }.Where(s => !string.IsNullOrWhiteSpace(s)));

    public static string Details(BookInfo book) =>
        string.Join(" · ", new[]
        {
            book.Publisher,
            book.PublishedDate,
            book.PageCount is { } n && n > 0 ? $"{n:N0} pages" : null,
        }.Where(s => !string.IsNullOrWhiteSpace(s)));
}

public static class SourceText
{
    private static readonly Lazy<SourceInfo[]> Sources = new(() => BookshelfFfiMethods.BookSources());

    public static IReadOnlyList<SourceInfo> All => Sources.Value;

    public static BookSource[] Usual => All.Where(s => s.Usual).Select(s => s.Source).ToArray();

    public static BookSource[] Backups => All.Where(s => !s.Usual).Select(s => s.Source).ToArray();

    public static bool IsUsual(BookSource source) => All.Any(s => s.Source == source && s.Usual);

    public static BookSource[] InOrder(IEnumerable<BookSource> sources)
    {
        var wanted = sources.ToHashSet();
        return All.Select(s => s.Source).Where(wanted.Contains).ToArray();
    }

    public static string Name(BookSource source) =>
        All.FirstOrDefault(s => s.Source == source)?.Name ?? BookshelfFfiMethods.BookSourceName(source);

    public static string State(SourceState state) => state switch
    {
        SourceState.Searching => "Searching…",
        SourceState.Found found => $"Found {found.Count}",
        SourceState.NothingFound => "Nothing found",
        SourceState.Skipped skipped => skipped.Reason,
        SourceState.Unavailable => "Unavailable",
        _ => "",
    };

    public static string Spoken(SourceStatus status) => status.State is SourceState.Unavailable unavailable
        ? $"{Name(status.Source)}: {unavailable.Message}"
        : $"{Name(status.Source)}: {State(status.State)}";

    public static string Picked(int picked, int of) => picked == 0 ? "· pick at least one" : $"· {picked} of {of} picked";

    public static string Or(IReadOnlyList<string> names) => Join(names, "or");

    public static string And(IReadOnlyList<string> names) => Join(names, "and");

    private static string Join(IReadOnlyList<string> names, string last) => names.Count switch
    {
        0 => "",
        1 => names[0],
        _ => $"{string.Join(", ", names.Take(names.Count - 1))} {last} {names[^1]}",
    };

    public static bool AllFailed(BookSearch search) =>
        search.Sources.Length > 0 && search.Sources.All(s => s.State is SourceState.Unavailable);

    public static string NothingFound(BookSearch search) =>
        "Nothing found in " + Or(search.Sources
            .Where(s => s.State is not SourceState.Unavailable)
            .Select(s => Name(s.Source))
            .ToList());

    public static string? Unanswered(BookSearch search)
    {
        var failed = search.Sources.Where(s => s.State is SourceState.Unavailable).Select(s => Name(s.Source)).ToList();
        if (failed.Count == 0) return null;
        var answered = search.Sources.Where(s => s.State is SourceState.Found).Select(s => Name(s.Source)).ToList();
        return search.Results.Length == 0 || answered.Count == 0
            ? $"{And(failed)} didn't answer."
            : $"{And(failed)} didn't answer, so these are from {And(answered)} only.";
    }

    public static string Found(int count) => count == 1 ? "1 book found" : $"{count} books found";
}

public static class BookText
{
    public const string EditedByYou = "Edited by you";

    public const string YourEdit = "✎ Your edit";

    public const string WikipediaCredit = "Description from Wikipedia (CC BY-SA)";

    public static bool CreditsWikipedia(BookInfo book) =>
        book.Source == BookSource.Inventaire
        && !string.IsNullOrWhiteSpace(book.Description)
        && !book.EditedFields.Contains(BookField.Description);

    public static string Label(BookField field) => field switch
    {
        BookField.Title => "Title",
        BookField.Subtitle => "Subtitle",
        BookField.Author => "Author",
        BookField.Publisher => "Publisher",
        BookField.PublishedDate => "Year",
        BookField.PageCount => "Pages",
        BookField.Isbn => "ISBN",
        BookField.Description => "About",
        _ => "Cover",
    };

    public static string FormLabel(BookField field, BookInfo? book)
    {
        var name = field == BookField.Description ? "About this book" : Label(field);
        return book is not null && book.EditedFields.Contains(field) ? $"{name} · edited" : name;
    }

    public static string Word(BookField field) => field switch
    {
        BookField.PageCount => "page count",
        BookField.Isbn => "ISBN",
        BookField.Description => "description",
        _ => Label(field).ToLowerInvariant(),
    };

    public static string UseLabel(string source, BookField field) => $"Use {source}’s {Word(field)}";
}

public static class UpdateText
{
    public const string Title = "Update details from a source";

    public const string Explainer =
        "Tick what you want to take. To start, only details you don’t have yet are ticked; " +
        "your own edits (" + BookText.YourEdit + ") are never ticked for you.";

    public const string WarningMore = "What you wrote there will be gone, though you can always edit it again.";

    public const string UpToDate = "Already up to date.";

    public const string Same = "Same";

    public const string NotSet = "Not set";

    public static IReadOnlyList<FieldComparison> Rows(BookComparison comparison) =>
        comparison.Fields.Where(f => f.Offered || (f.Same && !string.IsNullOrWhiteSpace(f.Current))).ToList();

    public static IReadOnlyList<BookField> ReplacedEdits(IEnumerable<FieldComparison> ticked) =>
        ticked.Where(f => f.Offered && f.EditedByYou).Select(f => f.Field).ToList();

    public static string? Warning(IReadOnlyList<BookField> replaced) => replaced.Count switch
    {
        0 => null,
        1 => $"This replaces your edit: {BookText.Label(replaced[0])}.",
        var n => $"This replaces {n} of your edits: {string.Join(", ", replaced.Select(BookText.Label))}.",
    };

    public static string Button(int ticked, int replaced) =>
        ticked == 0 ? "Nothing ticked"
        : replaced == 0 ? $"Use {ticked} ticked"
        : $"Replace {(replaced > 1 ? "my edits" : "my edit")} and use {ticked}";

    public static string From(string source) => $"From {source}";

    public static string Asking(BookSource source) =>
        source == BookSource.LibraryOfCongress
            ? $"Asking {SourceText.Name(source)}… It can take half a minute."
            : $"Asking {SourceText.Name(source)}…";

    public static string NoMatch(string source) => $"{source} has no match for this book.";

    public static string Found(string source, string title) => $"{source} found “{title}”.";
}

public sealed record BookForm(
    string Title, string Subtitle, string Author, string Publisher, string Year, string Pages, string Isbn, string Description)
{
    public static readonly BookForm Empty = new("", "", "", "", "", "", "", "");

    public static BookForm From(BookInfo book) => new(
        book.Title,
        book.Subtitle ?? "",
        book.Author ?? "",
        book.Publisher ?? "",
        book.PublishedDate ?? "",
        book.PageCount is { } pages ? pages.ToString(CultureInfo.InvariantCulture) : "",
        book.Isbn ?? "",
        book.Description ?? "");

    public string? Problem => Pages.Trim().Length > 0 && PageCount is null ? "Pages must be a whole number." : null;

    private long? PageCount =>
        long.TryParse(Pages.Trim(), NumberStyles.AllowThousands, CultureInfo.InvariantCulture, out var n) ? n : null;

    public BookEdit ToEdit(CoverChange cover) => new(
        Title,
        Blank(Subtitle),
        Blank(Author),
        Blank(Publisher),
        Blank(Year),
        PageCount,
        Blank(Isbn),
        Blank(Description.Replace("\r\n", "\n").Replace('\r', '\n')),
        cover);

    private static string? Blank(string text) => string.IsNullOrWhiteSpace(text) ? null : text;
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

using Bookshelf.Ffi;

namespace Bookshelf.Core;

public static class DemoJournal
{
    public sealed record Profiles(Profile Avery, Profile Sam, Profile Jo);

    private sealed record Book(
        string Key, string Title, string Author, string Year, int Pages, string About,
        BookSource Source = BookSource.OpenLibrary);

    private static readonly Book Earthsea = new("/works/DEMO1W", "A Wizard of Earthsea", "Ursula K. Le Guin", "1968", 183,
        "A boy with a gift for magic grows into it the hard way, chasing the shadow he let into the world.");
    private static readonly Book Dune = new("/works/DEMO2W", "Dune", "Frank Herbert", "1965", 412,
        "On a desert planet where water is worth more than gold, a young heir is drawn into a war over the most precious substance in the universe.");
    private static readonly Book Middlemarch = new("wd:Q670668", "Middlemarch", "George Eliot", "1871", 880,
        "A provincial town, a handful of marriages and a great many ambitions, observed with patience and wit.",
        BookSource.Inventaire);
    private static readonly Book Remains = new("/works/DEMO4W", "The Remains of the Day", "Kazuo Ishiguro", "1989", 245,
        "An English butler takes a motoring trip and, mile by mile, revisits a life of service.");
    private static readonly Book LeftHand = new("/works/DEMO5W", "The Left Hand of Darkness", "Ursula K. Le Guin", "1969", 304,
        "An envoy on a frozen world tries to understand a people who are neither men nor women.");
    private static readonly Book Piranesi = new("/works/DEMO6W", "Piranesi", "Susanna Clarke", "2020", 245,
        "A man lives in a house of endless halls, tides and statues, and keeps a careful journal of it.");
    private static readonly Book MobyDick = new("/works/DEMO7W", "Moby-Dick", "Herman Melville", "1851", 635,
        "A whaling voyage, a captain's obsession and a great deal about whales.");
    private static readonly Book Overstory = new("/works/DEMO8W", "The Overstory", "Richard Powers", "2018", 502,
        "Nine lives, and the trees that tie them together.");
    private static readonly Book Lighthouse = new("/works/DEMO9W", "To the Lighthouse", "Virginia Woolf", "1927", 209,
        "A family's summers by the sea, and the trip to the lighthouse that takes ten years.");

    public static readonly IReadOnlyList<SearchResult> SearchResults =
    [
        DemoResult(BookSource.OpenLibrary, "/works/DEMO21W", "A Wizard of Earthsea", null, "1968", 1),
        DemoResult(BookSource.Inventaire, "wd:Q1047298", "The Left Hand of Darkness", null, "1969", 2),
        DemoResult(BookSource.OpenLibrary, "/works/DEMO23W", "The Dispossessed", "An Ambiguous Utopia", "1974", 3),
        DemoResult(BookSource.Inventaire, "wd:Q1213589", "The Lathe of Heaven", null, "1971", null),
    ];

    private static readonly string[] DemoCovers =
    [
        "iVBORw0KGgoAAAANSUhEUgAAABIAAAAbCAIAAAD+o0jIAAAAHElEQVR42mPIbiomAzGMahvVNqptVNuotkGkDQCXy5xfKrJS6wAAAABJRU5ErkJggg==",
        "iVBORw0KGgoAAAANSUhEUgAAABIAAAAbCAIAAAD+o0jIAAAAHElEQVR42mOYlx1JBmIY1TaqbVTbqLZRbYNIGwAt26ArfFy+xQAAAABJRU5ErkJggg==",
        "iVBORw0KGgoAAAANSUhEUgAAABIAAAAbCAIAAAD+o0jIAAAAHElEQVR42mOIyesnAzGMahvVNqptVNuotkGkDQC4v48VzaLGyQAAAABJRU5ErkJggg==",
    ];

    public static byte[] SearchCover(long coverId) =>
        Convert.FromBase64String(DemoCovers[(int)(((coverId % DemoCovers.Length) + DemoCovers.Length) % DemoCovers.Length)]);

    private static SearchResult DemoResult(
        BookSource source, string key, string title, string? subtitle, string year, long? cover) =>
        new(Source: source, ExternalId: key, Title: title, Subtitle: subtitle, Author: "Ursula K. Le Guin", Isbn: null,
            Publisher: null, Description: "A demo book.", PublishedDate: year, PageCount: null, CoverUrl: null,
            ThumbnailUrl: null, CoverId: cover, EditionKey: null);

    public static BookSearch Search(IEnumerable<BookSource> sources)
    {
        var asked = SourceText.InOrder(sources);
        if (asked.Length == 0) asked = SourceText.Usual;
        var results = SearchResults.Where(r => asked.Contains(r.Source)).ToArray();
        var states = asked.Select(source =>
        {
            var found = results.Count(r => r.Source == source);
            return new SourceStatus(
                source,
                found > 0 ? new SourceState.Found((uint)found) : (SourceState)new SourceState.NothingFound());
        }).ToArray();
        return new BookSearch(results, states, true);
    }

    public const string MarkerFile = "bookshelf-demo-journal.txt";

    public enum FolderState
    {
        New,

        Demo,

        NotDemo,
    }

    public static FolderState Check(string folder)
    {
        if (!Directory.Exists(folder) || !Directory.EnumerateFileSystemEntries(folder).Any()) return FolderState.New;
        return File.Exists(Path.Combine(folder, MarkerFile)) ? FolderState.Demo : FolderState.NotDemo;
    }

    public static void Mark(string folder) =>
        File.WriteAllText(
            Path.Combine(folder, MarkerFile),
            "A demo journal made by Bookshelf for tests and screenshots. Nothing here is real.\n");

    public static async Task<Profiles> SeedAsync(JournalService journal, DateOnly today)
    {
        var avery = await journal.CreateProfileAsync("Avery", "avery@example.com");
        var sam = await journal.CreateProfileAsync("Sam");
        var jo = await journal.CreateProfileAsync("Jo");
        var lastYear = today.Year - 1;

        await AddAsync(journal, avery, LeftHand, today.AddDays(-11), null, LeftHandNotes);
        var piranesi = await AddAsync(journal, avery, Piranesi, today.AddDays(-2), null, "");
        await journal.EditBookAsync(
            avery.Id,
            piranesi.Id,
            (BookForm.From(piranesi) with { Publisher = "Bloomsbury", Pages = "272" }).ToEdit(new CoverChange.Keep()));
        await AddAsync(journal, avery, Dune, today.AddDays(-40), today.AddDays(-9), DuneNotes);
        await AddAsync(journal, avery, Earthsea, today.AddDays(-70), today.AddDays(-58), EarthseaNotes);
        await AddAsync(journal, avery, Middlemarch, new DateOnly(lastYear, 8, 2), new DateOnly(lastYear, 10, 19), MiddlemarchNotes);
        await AddAsync(journal, avery, Remains, new DateOnly(lastYear, 3, 6), new DateOnly(lastYear, 3, 15), RemainsNotes);
        await AddAsync(journal, avery, MobyDick, null, null, "Everyone says to skip the chapters about whales. I won't.");
        await AddAsync(journal, avery, Overstory, null, null, "");

        await AddAsync(journal, sam, Lighthouse, today.AddDays(-5), null, LighthouseNotes);
        await AddAsync(journal, sam, Dune, new DateOnly(lastYear, 11, 1), new DateOnly(lastYear, 11, 30), "Read it for the second time. Slower, *better*.");
        var shared = await AddAsync(journal, sam, Piranesi, null, null, "");
        await journal.EditBookAsync(
            sam.Id,
            shared.Id,
            (BookForm.From(shared) with { Isbn = "9781526622426" }).ToEdit(new CoverChange.Keep()));
        var teal = BookshelfFfiMethods.Accents().FirstOrDefault(a => a.Name == "Teal")?.Hex ?? "#2a7f7a";
        var settings = await journal.SettingsAsync(sam.Id);
        await journal.UpdateSettingsAsync(settings with
        {
            Theme = Theme.Dark,
            Accent = teal,
            HeadingFont = HeadingFont.Sans,
            WeekStart = WeekStart.Monday,
            DateFormat = DateFormat.YearMonthDay,
        });

        return new Profiles(avery, sam, jo);
    }

    private static async Task<BookInfo> AddAsync(
        JournalService journal, Profile who, Book b, DateOnly? started, DateOnly? finished, string notes)
    {
        var saved = await journal.SaveSearchResultAsync(who.Id, new SearchResult(
            Source: b.Source, ExternalId: b.Key, Title: b.Title, Subtitle: null, Author: b.Author, Isbn: null,
            Publisher: null, Description: b.About, PublishedDate: b.Year, PageCount: b.Pages, CoverUrl: null,
            ThumbnailUrl: null, CoverId: null, EditionKey: null));
        var shelf = finished is not null ? Shelf.Finished : started is not null ? Shelf.Reading : Shelf.Eventually;
        var id = await journal.AddToShelfAsync(who.Id, saved.Id, shelf);
        if (shelf != Shelf.Eventually) await journal.SetDatesAsync(id, started, finished);
        if (notes.Length > 0) await journal.SaveBodyAsync(id, notes);
        return saved;
    }

    private const string DuneNotes = """
        # What stayed with me

        The desert is the real main character. Every scene comes back to **water**: who has it, who wastes it, and who would die for it.

        - Paul's visions felt less like a gift and more like a trap.
        - The glossary at the back is worth reading *after* the ending.
        - Politics first, sand worms second. I didn't expect that.

        > Big ideas, told through small, careful rituals.

        I want to reread the first hundred pages now that I know where it all goes.
        """;

    private const string EarthseaNotes = """
        Short, and it never wastes a word. The idea that knowing something's **true name** gives you power over it stayed with me for days.

        Ged's mistake isn't a villain's. It's pride, and the whole book is him learning to own it.
        """;

    private const string MiddlemarchNotes = """
        ## Slow, then all at once

        It took me a month to get into it and a weekend to finish it. Dorothea and Lydgate both marry the wrong person for the *right* reasons, which is somehow worse.

        1. The narrator is wise without being smug.
        2. Nobody is a villain, not even Casaubon.
        3. The last paragraph is perfect.
        """;

    private const string RemainsNotes = """
        Stevens never says what he feels, and the book makes you hear it anyway. The pier scene at the end: I had to put it down for a minute.
        """;

    private const string LeftHandNotes = """
        Halfway through. The journey across the ice is the best thing I've read this year. Genly and Estraven are only now beginning to *see* each other.

        Questions for later:
        - Why does Genly keep getting Estraven wrong?
        - What does "shifgrethor" really protect?
        """;

    private const string LighthouseNotes = """
        # Notes so far

        Almost nothing happens and it's completely **absorbing**. The middle section, "Time Passes", covers ten years in a few pages, and it hits hard.

        - Mrs Ramsay holds the whole house together.
        - Lily's painting is the real *plot*.
        - The `[brackets]` hide the biggest events.

        > For nothing was simply one thing.

        ~~Skim the first part~~ Don't skim anything.
        """;
}

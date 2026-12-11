using Bookshelf.Ffi;

namespace Bookshelf.Core.Tests;

public sealed class AppLogicTests : IDisposable
{
    private readonly string _dir =
        Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), "bookshelf-app-tests-" + Guid.NewGuid().ToString("N"))).FullName;

    public void Dispose()
    {
        try
        {
            Directory.Delete(_dir, recursive: true);
        }
        catch (IOException)
        {
        }
        catch (UnauthorizedAccessException)
        {
        }
    }

    [Fact]
    public void AppStateRoundTripsAndForgivesBadFiles()
    {
        Assert.Null(AppState.Load(_dir).LastProfileId);

        Assert.True(new AppState { LastProfileId = "7f1c8f0e-8a4b" }.Save(_dir));
        Assert.Equal("7f1c8f0e-8a4b", AppState.Load(_dir).LastProfileId);
        Assert.False(File.Exists(Path.Combine(_dir, AppState.FileName + ".tmp")));

        var file = Path.Combine(_dir, AppState.FileName);
        File.WriteAllText(file, "{ not json");
        Assert.Null(AppState.Load(_dir).LastProfileId);
        File.WriteAllText(file, "null");
        Assert.Null(AppState.Load(_dir).LastProfileId);
        File.WriteAllText(file, new string(' ', 70 * 1024));
        Assert.Null(AppState.Load(_dir).LastProfileId);

        Assert.False(new AppState { LastProfileId = "x" }.Save(Path.Combine(_dir, "missing")));
    }

    [Fact]
    public async Task TheDemoJournalFillsEveryShelf()
    {
        using var journal = await JournalService.OpenAsync(Path.Combine(_dir, "demo"));
        var today = new DateOnly(2026, 9, 20);
        var demo = await DemoJournal.SeedAsync(journal, today);
        Assert.Equal(new[] { "Avery", "Jo", "Sam" }, (await journal.ProfilesAsync()).Select(p => p.Name));

        var now = new DateTimeOffset(2026, 9, 20, 12, 0, 0, TimeSpan.Zero);
        var reading = await journal.ShelfAsync(demo.Avery.Id, Shelf.Reading, now);
        var finished = await journal.ShelfAsync(demo.Avery.Id, Shelf.Finished, now);
        var someday = await journal.ShelfAsync(demo.Avery.Id, Shelf.Eventually, now);
        Assert.Equal(2u, reading.Total);
        Assert.Equal(4u, finished.Total);
        Assert.Equal(2u, finished.ThisYear);
        Assert.Equal(2u, someday.Total);

        var years = finished.Rows.OfType<ShelfRow.YearHeading>().Select(y => y.Year).ToArray();
        Assert.Equal(new[] { 2026, 2025 }, years);
        var dune = finished.Rows.OfType<ShelfRow.Entry>().First().Item;
        Assert.Equal("Dune", dune.Title);
        Assert.Contains("water", dune.Excerpt);
        Assert.Null(dune.CoverPath);
        Assert.False(dune.IsEdited);

        var piranesi = reading.Rows.OfType<ShelfRow.Entry>().Single(e => e.Item.Title == "Piranesi").Item;
        Assert.True(piranesi.IsEdited);
        var edited = await journal.BookAsync(piranesi.BookId);
        Assert.Equal(new[] { BookField.Publisher, BookField.PageCount, BookField.Isbn }, edited.EditedFields);
        Assert.Equal(272L, edited.PageCount);
        Assert.Equal("9781526622426", edited.Isbn);
        Assert.Equal(BookSource.OpenLibrary, edited.Source);
        Assert.Equal(new[] { "Sam", "Avery" }, edited.Editors.Select(e => e.Name));
        Assert.Equal("Multiple editors", piranesi.EditedWords);
        Assert.Null(edited.DescriptionCredit);
        Assert.Equal("Multiple editors", await JournalService.EditedPillAsync(edited, demo.Avery.Id));
        Assert.Equal("Multiple editors", await JournalService.EditedPillAsync(edited, demo.Sam.Id));
        Assert.StartsWith("Sam and you changed: publisher, pages, ISBN · ",
            await JournalService.EditedLineAsync(edited, demo.Avery.Id, DateFormat.Long));
        Assert.StartsWith("You and Avery changed: publisher, pages, ISBN · ",
            await JournalService.EditedLineAsync(edited, demo.Sam.Id, DateFormat.Long));
        var history = await journal.BookHistoryAsync(demo.Avery.Id, edited.Id, DateFormat.Long);
        Assert.Equal(new[] { "Sam changed ISBN", "You changed publisher, pages" }, history.Select(h => h.Text));
        Assert.All(history, h => Assert.False(string.IsNullOrWhiteSpace(h.Day)));
        Assert.True(history[0].AtMs >= history[1].AtMs);
        var samsHistory = await journal.BookHistoryAsync(demo.Sam.Id, edited.Id, DateFormat.Long);
        Assert.Equal(new[] { "You changed ISBN", "Avery changed publisher, pages" }, samsHistory.Select(h => h.Text));
        Assert.Null(dune.EditedWords);

        var middlemarch = finished.Rows.OfType<ShelfRow.Entry>().Single(e => e.Item.Title == "Middlemarch").Item;
        Assert.Equal("Description from Wikipedia (CC BY-SA)",
            (await journal.BookAsync(middlemarch.BookId)).DescriptionCredit);

        var sam = await journal.SettingsAsync(demo.Sam.Id);
        Assert.Equal(Theme.Dark, sam.Theme);
        Assert.Equal(WeekStart.Monday, sam.WeekStart);
        Assert.Equal(0u, (await journal.ShelfAsync(demo.Jo.Id, Shelf.Reading, now)).Total);
    }

    [Fact]
    public async Task DemoSearchResultsHaveMadeUpCoversAndSaveOffline()
    {
        var withCovers = DemoJournal.SearchResults.Where(r => r.CoverId is not null).ToList();
        Assert.Equal(DemoJournal.SearchResults.Count - 1, withCovers.Count);
        foreach (var result in withCovers)
        {
            var png = DemoJournal.SearchCover(result.CoverId!.Value);
            Assert.Equal(new byte[] { 0x89, 0x50, 0x4E, 0x47 }, png[..4]);
        }

        using var journal = await JournalService.OpenAsync(Path.Combine(_dir, "demo-search"));
        var avery = await journal.CreateProfileAsync("Avery");
        var book = await journal.SaveSearchResultAsync(avery.Id, DemoJournal.SearchResults[2]);
        Assert.Equal("An Ambiguous Utopia", book.Subtitle);
        Assert.Null(book.CoverPath);
        Assert.Equal(BookSource.OpenLibrary, book.Source);

        var usual = DemoJournal.Search([]);
        Assert.True(usual.Finished);
        Assert.Equal(4, usual.Results.Length);
        Assert.Equal(new[] { BookSource.OpenLibrary, BookSource.Inventaire }, usual.Sources.Select(s => s.Source));
        Assert.Equal(new SourceState.Found(2), usual.Sources[1].State);
        var backups = DemoJournal.Search(SourceText.Backups);
        Assert.Empty(backups.Results);
        Assert.All(backups.Sources, s => Assert.IsType<SourceState.NothingFound>(s.State));
    }

    [Fact]
    public void ShelfWords()
    {
        Assert.Equal(new[] { "Reading", "Finished", "Eventually" }, ShelfText.All.Select(ShelfText.Name));
        Assert.Equal("Someday", ShelfText.Heading(Shelf.Eventually));
        Assert.Equal("Books you've started will live here.", ShelfText.Empty(Shelf.Reading));
        Assert.Equal("Nothing on this shelf matches “dune”.", ShelfText.NoMatches(" dune "));
        Assert.Equal("1 match", ShelfText.Matches(1));
        Assert.Equal("3 matches", ShelfText.Matches(3));
    }

    [Fact]
    public void DatesAndTheirRules()
    {
        Assert.Null(ReadingDates.DaysText(null));
        Assert.Equal("Finished the same day", ReadingDates.DaysText(0));
        Assert.Equal("Finished in 1 day", ReadingDates.DaysText(1));
        Assert.Equal("Finished in 10 days", ReadingDates.DaysText(10));

        var sep1 = new DateOnly(2026, 9, 1);
        var sep9 = new DateOnly(2026, 9, 9);
        Assert.True(ReadingDates.CanStart(sep1, sep9));
        Assert.True(ReadingDates.CanStart(sep9, sep9));
        Assert.False(ReadingDates.CanStart(sep9, sep1));
        Assert.True(ReadingDates.CanStart(sep9, null));
        Assert.True(ReadingDates.CanFinish(sep9, sep1));
        Assert.False(ReadingDates.CanFinish(sep1, sep9));
        Assert.True(ReadingDates.CanFinish(sep1, null));

        var day = new DateOnly(2026, 9, 5);
        Assert.Equal("Sep 5, 2026", ReadingDates.Format(day, DateFormat.Long));
        Assert.Equal("09/05/2026", ReadingDates.Format(day, DateFormat.MonthDayYear));
        Assert.Equal("05/09/2026", ReadingDates.Format(day, DateFormat.DayMonthYear));
        Assert.Equal("2026-09-05", ReadingDates.Format(day, DateFormat.YearMonthDay));
        Assert.Equal("{year.full}-{month.integer(2)}-{day.integer(2)}", ReadingDates.PickerPattern(DateFormat.YearMonthDay));
    }

    [Fact]
    public void SearchResultLines()
    {
        var full = new SearchResult(
            BookSource.OpenLibrary, "/works/OL1W", "Dune", null, "Frank Herbert", null, null, null, "1965", null, null, null,
            null, null);
        Assert.Equal("Frank Herbert · 1965", SearchText.Byline(full));
        Assert.Equal("1965", SearchText.Byline(full with { Author = null }));
        Assert.Equal("", SearchText.Byline(full with { Author = " ", PublishedDate = null }));
        Assert.Equal("Frank Herbert · 1965 · ISBN 9780441013593", SearchText.Byline(full with { Isbn = " 9780441013593" }));

        var book = Book();
        Assert.Equal("Ace · 1965 · 412 pages", SearchText.Details(book));
        Assert.Equal("", SearchText.Details(book with { Publisher = null, PublishedDate = null, PageCount = 0 }));
    }

    private static BookInfo Book() => new(
        "b", "Dune", null, null, null, "Ace", "Sand, and the people of it.", "1965", 412, null,
        BookSource.OpenLibrary, false, false, [], null, [], null);

    private static BookSearch Searched(SearchResult[] results, params (BookSource Source, SourceState State)[] states) =>
        new(results, states.Select(s => new SourceStatus(s.Source, s.State)).ToArray(), true);

    [Fact]
    public void SourceWords()
    {
        Assert.Equal(new[] { BookSource.OpenLibrary, BookSource.Inventaire }, SourceText.Usual);
        Assert.Equal(5, SourceText.Backups.Length);
        Assert.DoesNotContain(BookSource.AddedByHand, SourceText.All.Select(s => s.Source));
        Assert.Equal(
            new[] { BookSource.OpenLibrary, BookSource.HathiTrust },
            SourceText.InOrder([BookSource.HathiTrust, BookSource.AddedByHand, BookSource.OpenLibrary]));
        Assert.Equal("Library of Congress", SourceText.Name(BookSource.LibraryOfCongress));

        Assert.Equal("Searching…", SourceText.State(new SourceState.Searching()));
        Assert.Equal("Found 12", SourceText.State(new SourceState.Found(12)));
        Assert.Equal("Nothing found", SourceText.State(new SourceState.NothingFound()));
        Assert.Equal("Needs an ISBN", SourceText.State(new SourceState.Skipped("Needs an ISBN")));
        Assert.Equal("Unavailable", SourceText.State(new SourceState.Unavailable("Couldn't connect to Crossref.")));
        Assert.Equal("Crossref: Couldn't connect to Crossref.",
            SourceText.Spoken(new SourceStatus(BookSource.Crossref, new SourceState.Unavailable("Couldn't connect to Crossref."))));

        Assert.Equal("· pick at least one", SourceText.Picked(0, 7));
        Assert.Equal("· 3 of 7 picked", SourceText.Picked(3, 7));
        Assert.Equal("A, B or C", SourceText.Or(["A", "B", "C"]));
        Assert.Equal("A and B", SourceText.And(["A", "B"]));
        Assert.Equal("1 book found", SourceText.Found(1));
        Assert.Equal("4 books found", SourceText.Found(4));
    }

    [Fact]
    public void WhatASearchSaysWhenSourcesComeUpEmptyOrDontAnswer()
    {
        var nothing = Searched([], (BookSource.OpenLibrary, new SourceState.NothingFound()),
            (BookSource.Inventaire, new SourceState.NothingFound()));
        Assert.Equal("Nothing found in Open Library or Inventaire", SourceText.NothingFound(nothing));
        Assert.Null(SourceText.Unanswered(nothing));
        Assert.False(SourceText.AllFailed(nothing));

        var halfDown = Searched([DemoJournal.SearchResults[0]], (BookSource.OpenLibrary, new SourceState.Found(1)),
            (BookSource.Inventaire, new SourceState.Unavailable("Couldn't connect to Inventaire.")));
        Assert.Equal("Inventaire didn't answer, so these are from Open Library only.", SourceText.Unanswered(halfDown));

        var allDown = Searched([], (BookSource.OpenLibrary, new SourceState.Unavailable("x")),
            (BookSource.Inventaire, new SourceState.Unavailable("y")));
        Assert.True(SourceText.AllFailed(allDown));
        Assert.Equal("Open Library and Inventaire didn't answer.", SourceText.Unanswered(allDown));
    }

    [Fact]
    public void BookWords()
    {
        var book = Book();
        Assert.Equal("Year", BookText.Label(BookField.PublishedDate));
        Assert.Equal("About", BookText.Label(BookField.Description));
        Assert.Equal("Title", BookText.FormLabel(BookField.Title, book));
        Assert.Equal("Title · edited", BookText.FormLabel(BookField.Title, book with { EditedFields = [BookField.Title] }));
        Assert.Equal("About this book", BookText.FormLabel(BookField.Description, null));
        Assert.Equal("Use Inventaire’s page count", BookText.UseLabel("Inventaire", BookField.PageCount));
        Assert.Equal("Use Inventaire’s ISBN", BookText.UseLabel("Inventaire", BookField.Isbn));
        Assert.Equal("Use Inventaire’s cover", BookText.UseLabel("Inventaire", BookField.Cover));
    }

    [Fact]
    public void UpdateFromASourceWords()
    {
        var you = new EditedBy.You();
        var sam = new EditedBy.Named("Sam");
        FieldComparison Row(BookField field, bool offered, bool same, bool edited, bool ticked, string? current = "x", EditedBy? editor = null) =>
            new(field, current, "y", same, offered, edited, ticked, editor);
        var comparison = new BookComparison("b", BookSource.Inventaire, "Piranesi", [
            Row(BookField.Title, true, false, true, false, editor: you),
            Row(BookField.Author, false, true, false, false),
            Row(BookField.PageCount, true, false, false, true, null),
            Row(BookField.Isbn, false, false, false, false, null),
            Row(BookField.Cover, true, false, true, false, editor: you),
        ], true, null);
        var rows = UpdateText.Rows(comparison);
        Assert.Equal(new[] { BookField.Title, BookField.Author, BookField.PageCount, BookField.Cover }, rows.Select(r => r.Field));

        var startTicked = rows.Where(r => r.Ticked).ToList();
        var none = UpdateText.ReplacedEdits(startTicked);
        Assert.Empty(none);
        Assert.Null(UpdateText.Warning(none));
        Assert.Equal("Use 1 ticked", UpdateText.Button(1, none));
        Assert.Equal("Nothing ticked", UpdateText.Button(0, none));

        var one = UpdateText.ReplacedEdits([rows[0], rows[2]]);
        Assert.Equal(new ReplacedEdit("Title", you), Assert.Single(one));
        Assert.Equal("✎ Your edit", UpdateText.Mark(rows[0].Editor));
        Assert.Equal("This replaces your edit: Title.", UpdateText.Warning(one));
        Assert.Equal("Replace my edit and use 2", UpdateText.Button(2, one));
        Assert.StartsWith("What you wrote there", UpdateText.WarningMore(one));

        var two = UpdateText.ReplacedEdits([rows[0], rows[3]]);
        Assert.Equal("This replaces 2 of your edits: Title, Cover.", UpdateText.Warning(two));
        Assert.Equal("Replace my edits and use 2", UpdateText.Button(2, two));

        var sams = UpdateText.ReplacedEdits([Row(BookField.Title, true, false, true, true, editor: sam)]);
        Assert.Equal("✎ Sam’s edit", UpdateText.Mark(sam));
        Assert.Equal("This replaces Sam’s edit: Title.", UpdateText.Warning(sams));
        Assert.Equal("Replace Sam’s edit and use 2", UpdateText.Button(2, sams));
        Assert.StartsWith("What Sam wrote there", UpdateText.WarningMore(sams));
        Assert.Equal("✎ Edited", UpdateText.Mark(null));

        var unknown = UpdateText.ReplacedEdits([Row(BookField.Title, true, false, true, true)]);
        Assert.Equal(new ReplacedEdit("Title", new EditedBy.Someone()), Assert.Single(unknown));
        Assert.Equal("This replaces an edit: Title.", UpdateText.Warning(unknown));

        var mixed = UpdateText.ReplacedEdits([
            Row(BookField.Title, true, false, true, true, editor: new EditedBy.Named("Ann")),
            Row(BookField.Author, true, false, true, true, editor: sam),
            Row(BookField.PageCount, true, false, false, true),
        ]);
        Assert.Equal("This replaces 2 edits by Ann and Sam: Title, Author.", UpdateText.Warning(mixed));
        Assert.Equal("Replace 2 edits and use 3", UpdateText.Button(3, mixed));
        Assert.StartsWith("What was written there", UpdateText.WarningMore(mixed));

        Assert.Equal("Crossref has no match for this book.", UpdateText.NoMatch("Crossref"));
        Assert.EndsWith("half a minute.", UpdateText.Asking(BookSource.LibraryOfCongress));
    }

    [Fact]
    public void TheBookFormBecomesAnEdit()
    {
        var form = BookForm.From(Book());
        Assert.Equal("412", form.Pages);
        Assert.Equal("", form.Subtitle);
        var edit = form.ToEdit(new CoverChange.Keep());
        Assert.Equal("Dune", edit.Title);
        Assert.Null(edit.Subtitle);
        Assert.Equal(412L, edit.PageCount);
        Assert.IsType<CoverChange.Keep>(edit.Cover);

        var typed = BookForm.Empty with { Title = "Notes", Pages = " 1,200 ", Description = "One\r\nTwo\rThree", Isbn = "  " };
        Assert.Null(typed.Problem);
        var made = typed.ToEdit(new CoverChange.Remove());
        Assert.Equal(1200L, made.PageCount);
        Assert.Equal("One\nTwo\nThree", made.Description);
        Assert.Null(made.Isbn);

        Assert.Equal("Pages must be a whole number.", (typed with { Pages = "about 300" }).Problem);
    }

    [Fact]
    public void EveryShortcutTheAppUsesIsInTheCoresTable()
    {
        foreach (var title in ShortcutKeys.Titles.All)
        {
            Assert.True(ShortcutKeys.Find(title) is not null, title);
        }
        Assert.Null(ShortcutKeys.Find("No such thing"));

        var add = ShortcutKeys.Find(ShortcutKeys.Titles.AddBook)!;
        Assert.Equal("Ctrl+N", ShortcutKeys.Label(add));
        Assert.Equal<(int, bool)?>(((int)'N', false), ShortcutKeys.VirtualKey(add.Key));

        var help = ShortcutKeys.Find(ShortcutKeys.Titles.Shortcuts)!;
        Assert.Equal("Ctrl+?", ShortcutKeys.Label(help));
        Assert.Equal<(int, bool)?>((0xBF, true), ShortcutKeys.VirtualKey(help.Key));

        var settings = ShortcutKeys.Find(ShortcutKeys.Titles.Settings)!;
        Assert.Equal(new[] { "Ctrl", "," }, ShortcutKeys.Keys(settings));
        Assert.Equal<(int, bool)?>((0xBC, false), ShortcutKeys.VirtualKey(settings.Key));

        Assert.Equal("F11", ShortcutKeys.Label(ShortcutKeys.Find(ShortcutKeys.Titles.FullScreen)!));
        Assert.Equal<(int, bool)?>((0x7A, false), ShortcutKeys.VirtualKey(new ShortcutKey.Function(11)));
        Assert.Equal("Esc", ShortcutKeys.Label(ShortcutKeys.Find(ShortcutKeys.Titles.LeaveFullScreen)!));
        Assert.Equal<(int, bool)?>(((int)'1', false), ShortcutKeys.VirtualKey(new ShortcutKey.Character("1")));
        Assert.Null(ShortcutKeys.VirtualKey(new ShortcutKey.Character("é")));
        Assert.Null(ShortcutKeys.VirtualKey(new ShortcutKey.Character("ab")));
    }

    [Fact]
    public void FullScreenAlsoHasAKeyOutsideTheFunctionRow()
    {
        var keys = ShortcutKeys.FindAll(ShortcutKeys.Titles.FullScreen);
        Assert.Equal(new[] { "F11", "Ctrl+Shift+Enter" }, keys.Select(ShortcutKeys.Label));
        Assert.Equal<(int, bool)?>((0x0D, false), ShortcutKeys.VirtualKey(keys[1].Key));
        Assert.Equal("F11 or Ctrl+Shift+Enter", ShortcutKeys.Labels(ShortcutKeys.Titles.FullScreen));
        Assert.Equal("Esc, F11 or Ctrl+Shift+Enter",
            ShortcutKeys.Labels(ShortcutKeys.Titles.LeaveFullScreen, ShortcutKeys.Titles.FullScreen));
        Assert.Null(ShortcutKeys.Labels("No such thing"));

        var row = BookshelfFfiMethods.Shortcuts(Platform.Windows)
            .SelectMany(g => g.Items)
            .Single(s => s.Title == ShortcutKeys.Titles.FullScreen);
        Assert.Equal(keys[1], Assert.IsType<Accel.Keys>(Assert.Single(row.Also)).Combo);

        var others = BookshelfFfiMethods.Shortcuts(Platform.Windows)
            .SelectMany(g => g.Items)
            .Where(s => s.Title != ShortcutKeys.Titles.FullScreen)
            .SelectMany(s => ShortcutKeys.FindAll(s.Title));
        Assert.DoesNotContain(keys[1], others);
    }

    [Fact]
    public void OnlyAReleaseBuildIsCalledBookshelf()
    {
        Assert.Equal("Bookshelf", ChannelNames.AppName(Channel.Stable));
        Assert.Equal("Bookshelf Preview", ChannelNames.AppName(Channel.Preview));
        Assert.Equal("io.github.e36lewis.Bookshelf", ChannelNames.AppId(Channel.Stable));
        Assert.Equal("io.github.e36lewis.Bookshelf.Preview", ChannelNames.AppId(Channel.Preview));
    }
}

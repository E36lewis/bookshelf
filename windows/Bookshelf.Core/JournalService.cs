using Bookshelf.Ffi;

namespace Bookshelf.Core;

public sealed class JournalService : IDisposable
{
    private readonly Journal _journal;
    private readonly SemaphoreSlim _queue = new(1, 1);

    private JournalService(Journal journal) => _journal = journal;

    public static Task<JournalService> OpenAsync(string directory) =>
        Task.Run(() =>
        {
            Directory.CreateDirectory(directory);
            return new JournalService(Journal.OpenAt(Path.GetFullPath(directory)));
        });

    public static Task<JournalService> OpenDefaultAsync(Channel channel) =>
        Task.Run(() => new JournalService(Journal.OpenDefault(channel)));

    public string DataDirectory => _journal.DataDir();

    public Task CloseAsync() => Run(() => _journal.Close());

    public Task<ulong> ChangeTokenAsync() => Run(() => _journal.ChangeToken());

    public Task<Profile[]> ProfilesAsync() => Run(() => _journal.Profiles());

    public Task<Profile> CreateProfileAsync(string name, string? email = null) =>
        Run(() => _journal.CreateProfile(name, email));

    public Task<Profile> RenameProfileAsync(string userId, string name) =>
        Run(() => _journal.RenameProfile(userId, name));

    public Task<Profile> SetProfileEmailAsync(string userId, string? email) =>
        Run(() => _journal.SetProfileEmail(userId, email));

    public Task DeleteProfileAsync(string userId) => Run(() => _journal.DeleteProfile(userId));

    public Task<ProfileSettings> SettingsAsync(string userId) => Run(() => _journal.Settings(userId));

    public Task UpdateSettingsAsync(ProfileSettings settings) =>
        Run(() => _journal.UpdateSettings(settings));

    public Task<ShelfView> ShelfAsync(string userId, Shelf shelf, DateTimeOffset? now = null)
    {
        var local = TimeZoneInfo.ConvertTime(now ?? DateTimeOffset.Now, TimeZoneInfo.Local);
        var today = JournalDate.ToText(DateOnly.FromDateTime(local.DateTime));
        var offset = (int)local.Offset.TotalMinutes;
        return Run(() => _journal.Shelf(userId, shelf, today, offset));
    }

    public Task<EntryDetail> EntryAsync(string summaryId) => Run(() => _journal.Entry(summaryId));

    public Task<string?> ExistingEntryAsync(string userId, string bookId) =>
        Run(() => _journal.ExistingEntry(userId, bookId));

    public Task<string> AddToShelfAsync(string userId, string bookId, Shelf shelf) =>
        Run(() => _journal.AddToShelf(userId, bookId, shelf));

    public Task<EntryDetail> SetDatesAsync(string summaryId, DateOnly? started, DateOnly? finished) =>
        Run(() => _journal.SetDates(summaryId, JournalDate.ToText(started), JournalDate.ToText(finished)));

    public Task<SaveResult> SaveBodyAsync(string summaryId, string body) =>
        Run(() => _failBodySaves
            ? throw new CoreException.Io("Saving is switched off for this test (--demo-save-fails).")
            : _journal.SaveBody(summaryId, body));

    private volatile bool _failBodySaves;

    public void FailBodySavesForTesting() => _failBodySaves = true;

    public Task<string> RescueBodyAsync(string title, string body) =>
        Run(() => _journal.RescueBody(title, body));

    public Task<string> ReadAgainAsync(string summaryId) => Run(() => _journal.ReadAgain(summaryId));

    public Task<RemovedEntry> RemoveEntryAsync(string summaryId) =>
        Run(() => _journal.RemoveEntry(summaryId));

    public Task RestoreEntryAsync(RemovedEntry removed) => Run(() => _journal.RestoreEntry(removed));

    public Task<BookSearch> SearchBooksAsync(string userId, string query, SearchBy by, BookSource[] sources) =>
        Beside(() => _journal.SearchBooks(userId, query, by, sources));

    public Task<SearchHandle> StartSearchAsync(string userId, string query, SearchBy by, BookSource[] sources) =>
        Beside(() => _journal.StartSearch(userId, query, by, sources));

    public static async IAsyncEnumerable<BookSearch> UpdatesAsync(SearchHandle handle)
    {
        while (await Task.Factory.StartNew(
                   () => NextUpdate(handle),
                   CancellationToken.None,
                   TaskCreationOptions.LongRunning,
                   TaskScheduler.Default).ConfigureAwait(false) is { } update)
        {
            yield return update;
        }
    }

    private static BookSearch? NextUpdate(SearchHandle handle)
    {
        try
        {
            return handle.NextUpdate();
        }
        catch (ObjectDisposedException)
        {
            return null;
        }
    }

    public Task<BookSource[]> SearchSourcesAsync(string userId) => Run(() => _journal.SearchSources(userId));

    public Task SetSearchSourcesAsync(string userId, BookSource[] sources) =>
        Run(() => _journal.SetSearchSources(userId, sources));

    public Task<byte[]?> SearchThumbnailAsync(string userId, string url) =>
        Beside(() => _journal.SearchThumbnail(userId, url));

    public Task<byte[]?> SearchCoverThumbnailAsync(string userId, long coverId) =>
        Beside(() => _journal.SearchCoverThumbnail(userId, coverId));

    public Task<BookInfo> BookAsync(string bookId) => Run(() => _journal.Book(bookId));

    public Task<BookInfo> AddBookAsync(BookEdit edit) => Beside(() => _journal.AddBook(edit));

    public Task<BookInfo> EditBookAsync(string userId, string bookId, BookEdit edit) =>
        Beside(() => _journal.EditBook(userId, bookId, edit));

    public Task<SourceMatch?> FindSourceMatchAsync(string userId, string bookId, BookSource source) =>
        Beside(() => _journal.FindSourceMatch(userId, bookId, source));

    public static Task<BookComparison> ComparisonAsync(SourceMatch match) => Task.Run(() => match.Comparison());

    public Task<BookInfo> ApplySourceMatchAsync(string userId, SourceMatch matched, BookField[] fields) =>
        Beside(() => _journal.ApplySourceMatch(userId, matched, fields));

    public static Task<string?> EditedLineAsync(BookInfo book, string viewerUserId, DateFormat format)
    {
        if (!book.IsEdited || book.EditedAtMs is not { } ms) return Task.FromResult<string?>(null);
        var offset = (int)TimeZoneInfo.Local.GetUtcOffset(DateTimeOffset.FromUnixTimeMilliseconds(ms)).TotalMinutes;
        return Task.Run(() => BookshelfFfiMethods.EditedLine(book, viewerUserId, format, offset));
    }

    public static Task<string?> EditedPillAsync(BookInfo book, string viewerUserId) =>
        book.IsEdited
            ? Task.Run(() => BookshelfFfiMethods.EditedPill(book, viewerUserId))
            : Task.FromResult<string?>(null);

    public Task<BookInfo> SaveSearchResultAsync(string userId, SearchResult result) =>
        Beside(() => _journal.SaveSearchResult(userId, result));

    public Task<BackupStatus> BackupStatusAsync() => Beside(() => _journal.BackupStatus());

    public Task SetBackupFolderAsync(string? folder) => Beside(() =>
    {
        _journal.SetBackupFolder(folder);
        return true;
    });

    public Task<string?> BackUpNowAsync() => Beside(() => _journal.BackUpNow());

    public Task<ExportResult> ExportMarkdownAsync(string userId, string folder) =>
        Beside(() => _journal.ExportMarkdown(userId, folder));

    private Task Run(Action call) => Run(() =>
    {
        call();
        return true;
    });

    private async Task<T> Run<T>(Func<T> call)
    {
        await _queue.WaitAsync().ConfigureAwait(false);
        try
        {
            return await Task.Run(call).ConfigureAwait(false);
        }
        finally
        {
            _queue.Release();
        }
    }

    private static Task<T> Beside<T>(Func<T> call) => Task.Run(call);

    public void Dispose()
    {
        _journal.Dispose();
        _queue.Dispose();
    }
}

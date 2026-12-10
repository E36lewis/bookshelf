using Bookshelf.Core;
using Bookshelf.Ffi;

namespace Bookshelf.Services;

internal sealed class Session
{
    private readonly ShelfView?[] _shelves = new ShelfView?[3];
    private (ulong Token, DateOnly Day, string UserId)? _builtFrom;

    public Session(JournalService journal) => Journal = journal;

    public JournalService Journal { get; }

    public IReadOnlyList<Profile> Profiles { get; private set; } = [];

    public Profile? Profile { get; private set; }

    public ProfileSettings? Settings { get; private set; }

    public Shelf CurrentShelf { get; set; } = Shelf.Reading;

    public string Query { get; private set; } = "";

    public string[] Terms { get; private set; } = [];

    public bool IsSearching => Terms.Length > 0;

    public event Action? ShelvesChanged;

    public event Action? SearchChanged;

    public event Action? ProfileChanged;

    public ShelfView? ViewOf(Shelf shelf) => _shelves[Index(shelf)];

    public bool Matches(ShelfEntry entry) => !IsSearching || BookshelfFfiMethods.Matches(entry.Haystack, Terms);

    public int MatchCount(Shelf shelf) =>
        ViewOf(shelf)?.Rows.OfType<ShelfRow.Entry>().Count(e => Matches(e.Item)) ?? 0;

    public async Task<IReadOnlyList<Profile>> LoadProfilesAsync()
    {
        Profiles = await Journal.ProfilesAsync();
        if (Profile is { } open) Profile = Profiles.FirstOrDefault(p => p.Id == open.Id);
        ProfileChanged?.Invoke();
        return Profiles;
    }

    public async Task OpenAsync(Profile profile)
    {
        var settings = await Journal.SettingsAsync(profile.Id);
        Profile = profile;
        Settings = settings;
        CurrentShelf = settings.StartShelf;
        _builtFrom = null;
        Array.Clear(_shelves);
        var folder = Journal.DataDirectory;
        await Task.Run(() => new AppState { LastProfileId = profile.Id }.Save(folder));
        ProfileChanged?.Invoke();
        await RefreshShelvesAsync();
    }

    public void Close()
    {
        Profile = null;
        Settings = null;
        _builtFrom = null;
        Array.Clear(_shelves);
        SetSearch("");
        ProfileChanged?.Invoke();
        ShelvesChanged?.Invoke();
    }

    public async Task UpdateSettingsAsync(ProfileSettings settings)
    {
        await Journal.UpdateSettingsAsync(settings);
        var dateFormatChanged = Settings?.DateFormat != settings.DateFormat;
        Settings = settings;
        if (dateFormatChanged) await RefreshShelvesAsync(force: true);
    }

    public async Task UpdateProfileAsync(Func<JournalService, string, Task<Profile>> change)
    {
        if (Profile is null) return;
        Profile = await change(Journal, Profile.Id);
        await LoadProfilesAsync();
    }

    public async Task RefreshShelvesAsync(bool force = false)
    {
        if (Profile is not { } profile) return;
        var token = await Journal.ChangeTokenAsync();
        var key = (token, DateOnly.FromDateTime(DateTime.Now), profile.Id);
        if (!force && _builtFrom == key) return;

        var views = new ShelfView[3];
        foreach (var shelf in ShelfText.All)
        {
            views[Index(shelf)] = await Journal.ShelfAsync(profile.Id, shelf);
        }
        if (Profile?.Id != profile.Id) return;
        views.CopyTo(_shelves, 0);
        _builtFrom = key;
        ShelvesChanged?.Invoke();
    }

    public void SetSearch(string text)
    {
        var query = text.Trim();
        if (query == Query) return;
        Query = query;
        Terms = query.Length == 0 ? [] : BookshelfFfiMethods.QueryTerms(query);
        SearchChanged?.Invoke();
    }

    public Task CloseJournalAsync() => Journal.CloseAsync();

    private static int Index(Shelf shelf) => shelf switch
    {
        Shelf.Reading => 0,
        Shelf.Finished => 1,
        _ => 2,
    };
}

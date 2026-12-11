using System.ComponentModel;
using Bookshelf.Controls;
using Bookshelf.Core;
using Bookshelf.Ffi;
using Bookshelf.Services;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Bookshelf.Dialogs;

public sealed class ResultItem(SearchResult result) : INotifyPropertyChanged
{
    public const int CoverWidth = 40;

    private ImageSource? _cover;

    public event PropertyChangedEventHandler? PropertyChanged;

    public SearchResult Result { get; } = result;
    public string Title => Result.Title;
    public string Subtitle { get; } = result.Subtitle?.Trim() ?? "";
    public Visibility SubtitleVisibility => Subtitle.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    public string Byline { get; } = SearchText.Byline(result);
    public Visibility BylineVisibility => Byline.Length > 0 ? Visibility.Visible : Visibility.Collapsed;

    public string SourceName { get; } = SourceText.Name(result.Source);
    public SourceMarker Marker { get; } = BookshelfFfiMethods.BookSourceMarker(result.Source);
    public Visibility DotVisibility => Marker == SourceMarker.Dot ? Visibility.Visible : Visibility.Collapsed;
    public Visibility SquareVisibility => Marker == SourceMarker.Square ? Visibility.Visible : Visibility.Collapsed;
    public Visibility RingVisibility => Marker == SourceMarker.Outline ? Visibility.Visible : Visibility.Collapsed;

    public string AutomationName =>
        string.Join(", ", new[]
        {
            Subtitle.Length > 0 ? $"{Title}: {Subtitle}" : Title,
            Byline,
            BookshelfFfiMethods.BookSourcePill(Result.Source),
        }.Where(s => s.Length > 0));

    public string Initial { get; } =
        result.Title.TrimStart().Length > 0 ? char.ToUpperInvariant(result.Title.TrimStart()[0]).ToString() : "";

    public FontFamily HeadingFont => Look.Heading;

    public ImageSource? Cover
    {
        get => _cover;
        set
        {
            _cover = value;
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Cover)));
            PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(PlaceholderVisibility)));
        }
    }

    public Visibility PlaceholderVisibility => _cover is null ? Visibility.Visible : Visibility.Collapsed;

    public override string ToString() => AutomationName;
}

public sealed partial class AddBookDialog : ContentDialog
{
    private const string SearchGlyph = "\uE721";

    private static readonly SemaphoreSlim CoverLoads = new(3, 3);

    private readonly DispatcherQueueTimer _debounce;
    private readonly Dictionary<string, Task<ImageSource?>> _covers = [];
    private readonly HashSet<BookSource> _picked = [.. SourceText.Usual];
    private readonly List<(CheckBox Box, BookSource Source)> _sourceBoxes = [];
    private SearchBy _by = SearchBy.Anything;
    private BookSource[]? _only;
    private SearchHandle? _handle;
    private SearchResult[] _shown = [];
    private int _generation;
    private int _announced = -1;
    private bool _everyTime;
    private bool _closed;

    public AddBookDialog()
    {
        InitializeComponent();
        _debounce = DispatcherQueue.CreateTimer();
        _debounce.Interval = TimeSpan.FromMilliseconds(400);
        _debounce.IsRepeating = false;
        _debounce.Tick += (_, _) => _ = SearchAsync();
        ByAnything.IsChecked = true;
        BuildSourceCards();
        ShowPicked();
        Idle();
        Opened += OnOpened;
        Query.Loaded += (_, _) => MainWindow.NameTextBox(Query);
        Closed += (_, _) =>
        {
            _closed = true;
            _debounce.Stop();
            StopSearch();
        };
    }

    internal string UserId { get; init; } = "";

    internal BookInfo? Saved { get; private set; }

    internal string? ExistingEntry { get; private set; }

    internal bool WantsHandForm { get; private set; }

    internal BookForm HandForm
    {
        get
        {
            var typed = Query.Text.Trim();
            return _by switch
            {
                SearchBy.Isbn => BookForm.Empty with { Isbn = typed },
                SearchBy.Author => BookForm.Empty with { Author = typed },
                _ => BookForm.Empty with { Title = typed },
            };
        }
    }

    private static Services.Session Session => MainWindow.Instance.Session;

    private BookSource[] Picked => SourceText.InOrder(_picked);

    private async void OnOpened(ContentDialog sender, ContentDialogOpenedEventArgs args)
    {
        Query.Focus(FocusState.Programmatic);
        BookSource[] saved;
        try
        {
            saved = await Session.Journal.SearchSourcesAsync(UserId);
        }
        catch (CoreException ex)
        {
            StartupLog.Step($"Couldn't read the profile's sources: {ex.UserMessage()}");
            return;
        }
        if (_closed || saved.Length == 0) return;
        _picked.Clear();
        _picked.UnionWith(saved);
        _everyTime = !_picked.SetEquals(SourceText.Usual);
        EveryTime.IsChecked = _everyTime;
        SyncSourceBoxes();
        ShowPicked();
        if (Query.Text.Trim().Length == 0) Idle();
    }

    private void BuildSourceCards()
    {
        var all = SourceText.All;
        for (var i = 0; i < all.Count; i++)
        {
            var info = all[i];
            if (i % 2 == 0) SourceGrid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var box = new CheckBox
            {
                Content = SourceCard(info),
                IsChecked = _picked.Contains(info.Source),
                MinWidth = 0,
                HorizontalAlignment = HorizontalAlignment.Stretch,
            };
            AutomationProperties.SetName(box, info.Usual ? $"{info.Name}, one of the usual two" : info.Name);
            AutomationProperties.SetHelpText(box, info.Note);
            box.Click += OnSourceClick;
            _sourceBoxes.Add((box, info.Source));
            var card = new Border { Style = Resource<Style>("SourceCardStyle"), Child = box };
            Grid.SetRow(card, i / 2);
            Grid.SetColumn(card, i % 2);
            SourceGrid.Children.Add(card);
        }
    }

    private static StackPanel SourceCard(SourceInfo info)
    {
        var name = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        if (SourcePills.Marker(info.Marker) is { } marker) name.Children.Add(marker);
        name.Children.Add(new TextBlock { Text = info.Name, Style = Resource<Style>("BodyStrongTextBlockStyle") });
        if (info.Usual)
        {
            name.Children.Add(new TextBlock
            {
                Text = "· usual",
                Style = Resource<Style>("CaptionSecondaryStyle"),
                VerticalAlignment = VerticalAlignment.Center,
            });
        }
        var note = new TextBlock
        {
            Text = info.Note,
            Style = Resource<Style>("CaptionSecondaryStyle"),
            TextWrapping = TextWrapping.Wrap,
        };
        var card = new StackPanel { Spacing = 2 };
        card.Children.Add(name);
        card.Children.Add(note);
        return card;
    }

    private void SyncSourceBoxes()
    {
        foreach (var (box, source) in _sourceBoxes) box.IsChecked = _picked.Contains(source);
    }

    private void ShowPicked()
    {
        PickedCount.Text = SourceText.Picked(_picked.Count, SourceText.All.Count);
        EveryTime.IsEnabled = _picked.Count > 0;
    }

    private async void OnSourceClick(object sender, RoutedEventArgs e)
    {
        foreach (var (box, source) in _sourceBoxes)
        {
            if (box.IsChecked == true) _picked.Add(source);
            else _picked.Remove(source);
        }
        ShowPicked();
        RestartSearch();
        await KeepPickedAsync();
    }

    private async void OnUseUsual(object sender, RoutedEventArgs e)
    {
        _picked.Clear();
        _picked.UnionWith(SourceText.Usual);
        SyncSourceBoxes();
        ShowPicked();
        RestartSearch();
        await KeepPickedAsync();
    }

    private async void OnEveryTimeClick(object sender, RoutedEventArgs e)
    {
        _everyTime = EveryTime.IsChecked == true;
        if (_everyTime) await KeepPickedAsync();
        else await KeepSourcesAsync(SourceText.Usual);
    }

    private Task KeepPickedAsync() =>
        _everyTime && _picked.Count > 0 ? KeepSourcesAsync(Picked) : Task.CompletedTask;

    private async Task KeepSourcesAsync(BookSource[] sources)
    {
        try
        {
            await Session.Journal.SetSearchSourcesAsync(UserId, sources);
        }
        catch (CoreException ex)
        {
            ShowProblem("Couldn't keep these sources", ex.UserMessage());
        }
    }

    private void OnSearchByChecked(object sender, RoutedEventArgs e)
    {
        _by = sender == ByTitle ? SearchBy.Title
            : sender == ByAuthor ? SearchBy.Author
            : sender == ByIsbn ? SearchBy.Isbn
            : SearchBy.Anything;
        RestartSearch();
    }

    private void OnAdvancedToggled(object sender, RoutedEventArgs e) =>
        AdvancedPanel.Visibility = AdvancedButton.IsChecked == true ? Visibility.Visible : Visibility.Collapsed;

    private void OnQueryChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        _only = null;
        _debounce.Stop();
        StopSearch();
        if (Query.Text.Trim().Length == 0)
        {
            Idle();
            return;
        }
        _debounce.Start();
    }

    private void OnQueryKeyDown(object sender, Microsoft.UI.Xaml.Input.KeyRoutedEventArgs e)
    {
        if (e.Key != Windows.System.VirtualKey.Escape) return;
        e.Handled = true;
        Hide();
    }

    private void OnQuerySubmitted(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        _debounce.Stop();
        _ = SearchAsync();
    }

    private void RestartSearch()
    {
        _only = null;
        if (Query.Text.Trim().Length == 0) return;
        _debounce.Stop();
        _ = SearchAsync();
    }

    private void SearchOnly(BookSource[] sources)
    {
        _only = sources;
        _debounce.Stop();
        _ = SearchAsync();
    }

    private void StopSearch()
    {
        _generation++;
        _announced = -1;
        _handle?.Cancel();
        _handle = null;
    }

    private async Task SearchAsync()
    {
        StopSearch();
        var query = Query.Text.Trim();
        if (query.Length == 0 || _closed) return;
        var sources = _only ?? Picked;
        if (sources.Length == 0)
        {
            ClearSearch();
            ShowHint(SearchGlyph, "Pick a source to search.", "Open Advanced and tick at least one source.");
            return;
        }
        var generation = _generation;
        Problem.IsOpen = false;
        Busy.Visibility = Visibility.Visible;
        if (App.Options.DemoJournal)
        {
            Show(DemoJournal.Search(sources));
            return;
        }

        SearchHandle handle;
        try
        {
            handle = await Session.Journal.StartSearchAsync(UserId, query, _by, sources);
        }
        catch (CoreException ex)
        {
            if (generation != _generation) return;
            Busy.Visibility = Visibility.Collapsed;
            ShowProblem("Search failed", ex.UserMessage());
            return;
        }
        if (generation != _generation)
        {
            handle.Cancel();
            handle.Dispose();
            return;
        }

        _handle = handle;
        try
        {
            await foreach (var update in JournalService.UpdatesAsync(handle))
            {
                if (generation != _generation) break;
                Show(update);
            }
        }
        finally
        {
            if (ReferenceEquals(_handle, handle)) _handle = null;
            handle.Cancel();
            handle.Dispose();
        }
    }

    private void Show(BookSearch search)
    {
        ShowStatuses(search);
        Busy.Visibility = search.Finished ? Visibility.Collapsed : Visibility.Visible;
        var count = search.Results.Length;
        if (count > 0)
        {
            if (!search.Results.SequenceEqual(_shown)) ShowResults(search.Results);
            if (_announced < 0 || (search.Finished && _announced != count))
            {
                _announced = count;
                MainWindow.Instance.Announce(SourceText.Found(count));
            }
        }
        else if (!search.Finished)
        {
            ShowHint(SearchGlyph, "Searching…", "Books appear here as each source answers.");
        }
        else if (SourceText.AllFailed(search))
        {
            var reason = search.Sources.Select(s => s.State).OfType<SourceState.Unavailable>().First().Message;
            ShowHint("\uE783", "Couldn't search", reason);
        }
        else
        {
            ShowNothing(search);
        }

        var asked = search.Sources.Select(s => s.Source).ToHashSet();
        var offerBackups = !SourceText.Backups.All(asked.Contains);
        var unanswered = SourceText.AllFailed(search) ? null : SourceText.Unanswered(search);
        UnansweredText.Text = unanswered ?? "";
        UnansweredNote.Visibility = unanswered is null ? Visibility.Collapsed : Visibility.Visible;
        BackupsTooButton.Visibility = count > 0 && offerBackups ? Visibility.Visible : Visibility.Collapsed;
        Footer.Visibility = search.Finished && count > 0 ? Visibility.Visible : Visibility.Collapsed;
        FooterBackups.Visibility = offerBackups ? Visibility.Visible : Visibility.Collapsed;
        FooterOr.Visibility = FooterBackups.Visibility;
    }

    private void ShowStatuses(BookSearch search)
    {
        Statuses.Children.Clear();
        Statuses.Children.Add(new TextBlock
        {
            Text = search.Finished ? "Searched" : "Searching",
            Style = Resource<Style>("CaptionSecondaryStyle"),
            VerticalAlignment = VerticalAlignment.Center,
        });
        foreach (var status in search.Sources) Statuses.Children.Add(SourcePills.Status(status));
        Statuses.Visibility = Visibility.Visible;
    }

    private void ShowResults(SearchResult[] results)
    {
        _shown = results;
        var items = results.Select(r => new ResultItem(r)).ToList();
        Results.ItemsSource = items;
        foreach (var item in items) _ = ShowCoverAsync(item);
        Results.Visibility = Visibility.Visible;
        Hint.Visibility = Visibility.Collapsed;
        Nothing.Visibility = Visibility.Collapsed;
    }

    private void ShowNothing(BookSearch search)
    {
        ClearResults();
        Hint.Visibility = Visibility.Collapsed;
        NothingTitle.Text = SourceText.NothingFound(search);
        var asked = search.Sources.Select(s => s.Source).ToHashSet();
        var offer = !SourceText.Backups.All(asked.Contains);
        BackupChoices.Children.Clear();
        if (offer)
        {
            var all = new Button { Content = "Search all backups", Style = Resource<Style>("PrimaryButtonStyle") };
            AutomationProperties.SetName(all, "Search all backups");
            all.Click += (_, _) => SearchOnly(SourceText.Backups);
            BackupChoices.Children.Add(all);
            foreach (var source in SourceText.Backups)
            {
                var name = SourceText.Name(source);
                var chip = new Button { Content = name, Style = Resource<Style>("PillButtonStyle") };
                AutomationProperties.SetName(chip, $"Search {name}");
                chip.Click += (_, _) => SearchOnly([source]);
                BackupChoices.Children.Add(chip);
            }
        }
        BackupsText.Visibility = offer ? Visibility.Visible : Visibility.Collapsed;
        BackupChoices.Visibility = offer ? Visibility.Visible : Visibility.Collapsed;
        Nothing.Visibility = Visibility.Visible;
        ScreenReader.LiveRegionChanged(NothingTitle);
    }

    private void OnBackupsToo(object sender, RoutedEventArgs e) =>
        SearchOnly(SourceText.InOrder((_only ?? Picked).Concat(SourceText.Backups)));

    private void OnAddByHand(object sender, RoutedEventArgs e)
    {
        WantsHandForm = true;
        Hide();
    }

    private async void OnResultClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is not ResultItem item) return;
        _debounce.Stop();
        StopSearch();
        Results.IsEnabled = false;
        Query.IsEnabled = false;
        Busy.Visibility = Visibility.Visible;
        Problem.IsOpen = false;
        try
        {
            var book = await Session.Journal.SaveSearchResultAsync(UserId, item.Result);
            ExistingEntry = await Session.Journal.ExistingEntryAsync(UserId, book.Id);
            Saved = book;
            Hide();
        }
        catch (CoreException ex)
        {
            ShowProblem("Couldn't add it", ex.UserMessage());
        }
        finally
        {
            Results.IsEnabled = true;
            Query.IsEnabled = true;
            Busy.Visibility = Visibility.Collapsed;
        }
    }

    private async Task ShowCoverAsync(ResultItem item)
    {
        var key = App.Options.DemoJournal
            ? item.Result.CoverId is { } id ? $"demo:{id}" : null
            : item.Result.ThumbnailUrl;
        if (key is null) return;
        if (!_covers.TryGetValue(key, out var load)) _covers[key] = load = LoadCoverAsync(item.Result);
        if (await load is { } cover) item.Cover = cover;
    }

    private async Task<ImageSource?> LoadCoverAsync(SearchResult result)
    {
        await CoverLoads.WaitAsync();
        try
        {
            if (_closed) return null;
            var bytes = App.Options.DemoJournal
                ? result.CoverId is { } id ? DemoJournal.SearchCover(id) : null
                : result.ThumbnailUrl is { } url ? await Session.Journal.SearchThumbnailAsync(UserId, url) : null;
            return bytes is null ? null : await Covers.FromBytesAsync(bytes, ResultItem.CoverWidth);
        }
        catch (CoreException ex)
        {
            StartupLog.Step($"No cover for a search result: {ex.UserMessage()}");
            return null;
        }
        finally
        {
            CoverLoads.Release();
        }
    }

    private void Idle()
    {
        ClearSearch();
        var names = Picked.Select(SourceText.Name).ToList();
        ShowHint(SearchGlyph, "Find a book",
            names.Count == 0 ? "Pick a source to search." : $"Results come from {SourceText.And(names)}.");
    }

    private void ClearSearch()
    {
        Busy.Visibility = Visibility.Collapsed;
        Statuses.Visibility = Visibility.Collapsed;
        UnansweredNote.Visibility = Visibility.Collapsed;
        Footer.Visibility = Visibility.Collapsed;
    }

    private void ClearResults()
    {
        _shown = [];
        Results.ItemsSource = null;
        Results.Visibility = Visibility.Collapsed;
    }

    private void ShowHint(string glyph, string title, string text)
    {
        ClearResults();
        Nothing.Visibility = Visibility.Collapsed;
        HintGlyph.Glyph = glyph;
        var changed = HintTitle.Text != title;
        HintTitle.Text = title;
        HintText.Text = text;
        Hint.Visibility = Visibility.Visible;
        if (changed) ScreenReader.LiveRegionChanged(HintTitle);
    }

    private void ShowProblem(string title, string message)
    {
        Problem.Title = title;
        Problem.Message = message;
        ScreenReader.Open(Problem);
    }

    private static T Resource<T>(string key) => (T)Application.Current.Resources[key];
}

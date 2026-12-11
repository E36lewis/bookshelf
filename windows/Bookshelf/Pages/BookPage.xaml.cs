using Bookshelf.Controls;
using Bookshelf.Core;
using Bookshelf.Dialogs;
using Bookshelf.Ffi;
using Bookshelf.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Navigation;
using Windows.System;

namespace Bookshelf.Pages;

public sealed partial class BookPage : BookshelfPage
{
    private string _id = "";
    private EntryDetail? _entry;
    private bool _updating;

    public BookPage()
    {
        InitializeComponent();
        Keys.Add(WriteButton, ShortcutKeys.Titles.Write, Write);
        Keys.Add(ReadButton, ShortcutKeys.Titles.Read, Read);
        Keys.Add(this, VirtualKey.Delete, VirtualKeyModifiers.None, () => _ = RemoveAsync(), exceptWhileTyping: true);
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        _id = e.Parameter as string ?? "";
        try
        {
            Show(await Session.Journal.EntryAsync(_id));
        }
        catch (CoreException ex)
        {
            ShowProblem("Couldn't open this book", ex.UserMessage());
        }
    }

    private void Show(EntryDetail entry)
    {
        _entry = entry;
        var book = entry.Book;
        BookTitle.Text = book.Title;
        BookTitle.FontFamily = Look.Heading;
        SetText(Subtitle, book.Subtitle);
        Subtitle.FontFamily = Look.Heading;
        SetText(Author, book.Author);
        SetText(Details, SearchText.Details(book));
        CoverInitial.Text = book.Title.TrimStart().Length > 0 ? char.ToUpperInvariant(book.Title.TrimStart()[0]).ToString() : "";
        CoverInitial.FontFamily = Look.Heading;
        _ = ShowCoverAsync(book.CoverPath);

        Description.Text = book.Description ?? "";
        About.Visibility = string.IsNullOrWhiteSpace(book.Description) ? Visibility.Collapsed : Visibility.Visible;
        DescriptionCredit.Text = book.DescriptionCredit ?? "";
        DescriptionCredit.Visibility = book.DescriptionCredit is null ? Visibility.Collapsed : Visibility.Visible;
        HistoryItem.Visibility = book.HasHistory ? Visibility.Visible : Visibility.Collapsed;
        _ = ShowProvenanceAsync(book);

        ShowDates(entry);
        _ = ShowSummaryAsync(entry.Body);
    }

    private async Task ShowProvenanceAsync(BookInfo book)
    {
        Pills.Children.Clear();
        Pills.Children.Add(SourcePills.From(book.Source));
        SetText(ChangedLine, null);
        var viewer = Session.Profile?.Id ?? "";
        string? pill = null;
        string? line = null;
        try
        {
            pill = await JournalService.EditedPillAsync(book, viewer);
            line = await JournalService.EditedLineAsync(book, viewer, Session.Settings?.DateFormat ?? DateFormat.Long);
        }
        catch (CoreException ex)
        {
            StartupLog.Step($"No edited line: {ex.UserMessage()}");
        }
        if (!ReferenceEquals(_entry?.Book, book)) return;
        if (pill is not null)
        {
            Pills.Children.Add(book.Editors.Length > 1 ? SourcePills.EditedButton(pill, OnEditHistory) : (FrameworkElement)SourcePills.Edited(pill));
        }
        SetText(ChangedLine, line);
    }

    private async void OnEditDetails(object sender, RoutedEventArgs e)
    {
        if (_entry is not { } entry || Session.Profile is not { } profile) return;
        if (await BookFormDialog.EditAsync(profile.Id, entry.Book) is null) return;
        await ReloadAsync("Details saved");
    }

    private async void OnUpdateFromSource(object sender, RoutedEventArgs e)
    {
        if (_entry is not { } entry || Session.Profile is not { } profile) return;
        if (await UpdateDialog.ShowAsync(profile.Id, entry.Book) is null) return;
        await ReloadAsync("Details updated");
    }

    private async void OnEditHistory(object sender, RoutedEventArgs e)
    {
        if (_entry is not { } entry || Session.Profile is not { } profile) return;
        try
        {
            await EditHistoryDialog.ShowAsync(profile.Id, entry.Book.Id, Session.Settings?.DateFormat ?? DateFormat.Long);
        }
        catch (CoreException ex)
        {
            ShowProblem("Couldn't show the edit history", ex.UserMessage());
        }
    }

    private async Task ReloadAsync(string done)
    {
        try
        {
            var entry = await Session.Journal.EntryAsync(_id);
            Show(entry);
            Shell.RetitleBook(_id, entry.Book.Title);
            Problem.IsOpen = false;
            Shell.Announce(done);
            await Session.RefreshShelvesAsync();
        }
        catch (CoreException ex)
        {
            ShowProblem("Couldn't open this book", ex.UserMessage());
        }
    }

    private static void SetText(TextBlock block, string? text)
    {
        block.Text = text ?? "";
        block.Visibility = string.IsNullOrWhiteSpace(text) ? Visibility.Collapsed : Visibility.Visible;
    }

    private async Task ShowCoverAsync(string? path)
    {
        var cover = await Covers.LoadAsync(path, (int)CoverFrame.Width);
        CoverImage.Source = cover;
        CoverStandIn.Visibility = cover is null ? Visibility.Visible : Visibility.Collapsed;
    }

    private static DateOnly Today => DateOnly.FromDateTime(DateTime.Now);

    private static DateTimeOffset At(DateOnly day) => new(day.ToDateTime(TimeOnly.MinValue));

    private static DateOnly? Day(DateTimeOffset? at) => at is { } d ? DateOnly.FromDateTime(d.Date) : null;

    private void ShowDates(EntryDetail entry)
    {
        _updating = true;
        try
        {
            var settings = Session.Settings;
            var started = entry.StartedDate();
            var finished = entry.FinishedDate();
            var earliest = At(Today.AddYears(-120));
            var latest = At(Today.AddYears(20));
            foreach (var picker in new[] { StartedPicker, FinishedPicker })
            {
                picker.FirstDayOfWeek = settings?.WeekStart == WeekStart.Monday
                    ? Windows.Globalization.DayOfWeek.Monday
                    : Windows.Globalization.DayOfWeek.Sunday;
                picker.DateFormat = ReadingDates.PickerPattern(settings?.DateFormat ?? DateFormat.Long);
                picker.MinDate = earliest;
                picker.MaxDate = latest;
            }
            StartedPicker.Date = started is { } s ? At(s) : null;
            FinishedPicker.Date = finished is { } f ? At(f) : null;
            if (finished is { } end) StartedPicker.MaxDate = At(end);
            if (started is { } start) FinishedPicker.MinDate = At(start);

            StartedToday.IsEnabled = ReadingDates.CanStart(Today, finished) && started != Today;
            FinishedToday.IsEnabled = ReadingDates.CanFinish(Today, started) && finished != Today;
            StartedClear.IsEnabled = started is not null;
            FinishedClear.IsEnabled = finished is not null;
            SetText(DaysText, ReadingDates.DaysText(entry.Days));
        }
        finally
        {
            _updating = false;
        }
    }

    private void OnStartedChanged(CalendarDatePicker sender, CalendarDatePickerDateChangedEventArgs args)
    {
        if (!_updating && _entry is { } entry) _ = SaveDatesAsync(Day(args.NewDate), entry.FinishedDate());
    }

    private void OnFinishedChanged(CalendarDatePicker sender, CalendarDatePickerDateChangedEventArgs args)
    {
        if (!_updating && _entry is { } entry) _ = SaveDatesAsync(entry.StartedDate(), Day(args.NewDate));
    }

    private void OnStartedToday(object sender, RoutedEventArgs e)
    {
        if (_entry is { } entry) _ = SaveDatesAsync(Today, entry.FinishedDate());
    }

    private void OnFinishedToday(object sender, RoutedEventArgs e)
    {
        if (_entry is { } entry) _ = SaveDatesAsync(entry.StartedDate(), Today);
    }

    private void OnStartedClear(object sender, RoutedEventArgs e)
    {
        if (_entry is { } entry) _ = SaveDatesAsync(null, entry.FinishedDate());
    }

    private void OnFinishedClear(object sender, RoutedEventArgs e)
    {
        if (_entry is { } entry) _ = SaveDatesAsync(entry.StartedDate(), null);
    }

    private async Task SaveDatesAsync(DateOnly? started, DateOnly? finished)
    {
        if (_entry is null) return;
        try
        {
            var saved = await Session.Journal.SetDatesAsync(_id, started, finished);
            _entry = saved;
            Problem.IsOpen = false;
            ShowDates(saved);
            Shell.Announce(DaysText.Visibility == Visibility.Visible ? $"Dates saved. {DaysText.Text}" : "Dates saved");
            await Session.RefreshShelvesAsync();
        }
        catch (CoreException ex)
        {
            ShowProblem("Couldn't save the dates", ex.UserMessage());
            ShowDates(_entry);
        }
    }

    private async Task ShowSummaryAsync(string body)
    {
        var empty = string.IsNullOrWhiteSpace(body);
        WriteLabel.Text = empty ? "Write" : "Edit";
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(WriteButton, WriteLabel.Text);
        ReadButton.Visibility = empty ? Visibility.Collapsed : Visibility.Visible;
        NothingYet.Visibility = empty ? Visibility.Visible : Visibility.Collapsed;
        Preview.Visibility = empty ? Visibility.Collapsed : Visibility.Visible;
        if (empty) return;
        var blocks = await Task.Run(() => BookshelfFfiMethods.RenderMarkdown(body));
        MarkdownRenderer.Render(Preview, blocks, 16, Look.Reading, Look.Heading);
    }

    private void Write()
    {
        if (_entry is not null) Frame.Navigate(typeof(WriterPage), _id, new DrillInNavigationTransitionInfo());
    }

    private void Read()
    {
        if (_entry is { } entry && !string.IsNullOrWhiteSpace(entry.Body))
        {
            Frame.Navigate(typeof(ReaderPage), _id, new DrillInNavigationTransitionInfo());
        }
    }

    private void OnWrite(object sender, RoutedEventArgs e) => Write();

    private void OnRead(object sender, RoutedEventArgs e) => Read();

    private void OnSummaryTapped(object sender, TappedRoutedEventArgs e) => Write();

    private async void OnReadAgain(object sender, RoutedEventArgs e)
    {
        if (_entry is null) return;
        try
        {
            var again = await Session.Journal.ReadAgainAsync(_id);
            await Session.RefreshShelvesAsync();
            Frame.Navigate(typeof(BookPage), again, new SuppressNavigationTransitionInfo());
            if (Frame.BackStack.Count > 0) Frame.BackStack.RemoveAt(Frame.BackStack.Count - 1);
            Shell.ShowNotice("New reading started today", InfoBarSeverity.Success);
        }
        catch (CoreException ex)
        {
            ShowProblem("Couldn't start a new reading", ex.UserMessage());
        }
    }

    private void OnRemove(object sender, RoutedEventArgs e) => _ = RemoveAsync();

    private async Task RemoveAsync()
    {
        if (_entry is null) return;
        try
        {
            var removed = await Session.Journal.RemoveEntryAsync(_id);
            _entry = null;
            if (Frame.CanGoBack) Frame.GoBack();
            else Shell.ShowShelf(Session.CurrentShelf);
            Shell.ShowRemoved(removed);
            await Session.RefreshShelvesAsync();
        }
        catch (CoreException ex)
        {
            ShowProblem("Couldn't remove it", ex.UserMessage());
        }
    }

    private void ShowProblem(string title, string message)
    {
        Problem.Title = title;
        Problem.Message = message;
        ScreenReader.Open(Problem);
    }
}

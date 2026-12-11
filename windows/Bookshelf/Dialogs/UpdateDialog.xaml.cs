using Bookshelf.Controls;
using Bookshelf.Core;
using Bookshelf.Ffi;
using Bookshelf.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Bookshelf.Dialogs;

public sealed partial class UpdateDialog : ContentDialog
{
    private const int ThumbWidth = 34;

    private readonly string _userId;
    private readonly BookInfo _book;
    private readonly BookSource _start;
    private readonly List<(RadioButton Choice, BookSource Source)> _choices = [];
    private readonly List<(CheckBox Box, FieldComparison Row)> _ticks = [];
    private SourceMatch? _match;
    private EditedBy? _editor;
    private BookSource? _source;
    private int _asked;
    private bool _closed;

    private UpdateDialog(string userId, BookInfo book)
    {
        InitializeComponent();
        _userId = userId;
        _book = book;
        _start = SourceText.All.Any(s => s.Source == book.Source) ? book.Source : SourceText.Usual[0];
        Explainer.Text = UpdateText.Explainer;
        PrimaryButtonStyle = Resource<Style>("PrimaryButtonStyle");
        BuildChoices(all: !SourceText.IsUsual(_start));
        Opened += (_, _) =>
        {
            if (_choices.FirstOrDefault(c => c.Source == _start).Choice is { } first) first.IsChecked = true;
        };
        Closed += (_, _) =>
        {
            _closed = true;
            _asked++;
            ForgetMatch();
        };
    }

    internal BookInfo? Updated { get; private set; }

    internal static async Task<BookInfo?> ShowAsync(string userId, BookInfo book)
    {
        var dialog = new UpdateDialog(userId, book);
        await DialogHost.ShowAsync(dialog);
        return dialog.Updated;
    }

    private static Services.Session Session => MainWindow.Instance.Session;

    private void BuildChoices(bool all)
    {
        SourceChoices.Children.Clear();
        _choices.Clear();
        SourceChoices.Children.Add(new TextBlock
        {
            Text = "Compare with",
            Style = Resource<Style>("SecondaryTextStyle"),
            VerticalAlignment = VerticalAlignment.Center,
        });
        foreach (var info in SourceText.All.Where(s => all || s.Usual))
        {
            var label = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
            if (SourcePills.Marker(info.Marker) is { } marker) label.Children.Add(marker);
            label.Children.Add(new TextBlock { Text = info.Name });
            var choice = new RadioButton
            {
                Content = label,
                GroupName = "UpdateSource",
                IsChecked = info.Source == _source,
                Style = Resource<Style>("ShelfTabStyle"),
            };
            AutomationProperties.SetName(choice, info.Name);
            AutomationProperties.SetHelpText(choice, info.Note);
            var source = info.Source;
            choice.Checked += (_, _) => Pick(source);
            _choices.Add((choice, source));
            SourceChoices.Children.Add(choice);
        }
        if (all) return;
        var more = new HyperlinkButton { Content = "More sources", VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(more, "More sources");
        more.Click += (_, _) =>
        {
            BuildChoices(all: true);
            _choices.FirstOrDefault(c => !SourceText.IsUsual(c.Source)).Choice?.Focus(FocusState.Keyboard);
        };
        SourceChoices.Children.Add(more);
    }

    private void SetChoicesEnabled(bool enabled)
    {
        foreach (var (choice, _) in _choices) choice.IsEnabled = enabled;
    }

    private async void Pick(BookSource source)
    {
        if (_source == source) return;
        _source = source;
        var asked = ++_asked;
        ForgetMatch();
        Compare.Visibility = Visibility.Collapsed;
        Outcome.Visibility = Visibility.Collapsed;
        Problem.IsOpen = false;
        UpdateButton();
        AskingText.Text = UpdateText.Asking(source);
        Asking.Visibility = Visibility.Visible;
        try
        {
            var match = await Session.Journal.FindSourceMatchAsync(_userId, _book.Id, source);
            if (asked != _asked)
            {
                match?.Dispose();
                return;
            }
            if (match is null)
            {
                ShowOutcome(UpdateText.NoMatch(SourceText.Name(source)));
                return;
            }
            _match = match;
            var comparison = await JournalService.ComparisonAsync(match);
            if (asked != _asked) return;
            ShowComparison(comparison);
        }
        catch (CoreException ex)
        {
            if (asked == _asked) ShowError("Couldn't compare", ex.UserMessage());
        }
        catch (ObjectDisposedException)
        {
        }
        finally
        {
            if (asked == _asked) Asking.Visibility = Visibility.Collapsed;
        }
    }

    private void ForgetMatch()
    {
        _ticks.Clear();
        Table.Children.Clear();
        Warning.IsOpen = false;
        _match?.Dispose();
        _match = null;
    }

    private void ShowComparison(BookComparison comparison)
    {
        if (!comparison.HasChanges)
        {
            ShowOutcome(UpdateText.UpToDate);
            return;
        }
        var name = SourceText.Name(comparison.Source);
        FoundLine.Text = UpdateText.Found(name, comparison.FoundTitle);
        BuildTable(comparison, name);
        Compare.Visibility = Visibility.Visible;
        UpdateButton();
    }

    private void BuildTable(BookComparison comparison, string name)
    {
        _editor = comparison.Editor;
        Table.Children.Clear();
        Table.RowDefinitions.Clear();
        Table.ColumnDefinitions.Clear();
        Table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(40) });
        Table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(90) });
        Table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Table.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        Table.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        string[] headings = ["Use", "Detail", "Yours now", UpdateText.From(name)];
        for (var c = 0; c < headings.Length; c++) Place(Heading(headings[c]), 0, c);

        var r = 0;
        foreach (var row in UpdateText.Rows(comparison))
        {
            r++;
            Table.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            if (row.Offered)
            {
                var box = new CheckBox { IsChecked = row.Ticked, MinWidth = 0, VerticalAlignment = VerticalAlignment.Top };
                AutomationProperties.SetName(box, BookText.UseLabel(name, row.Field));
                box.Click += (_, _) => UpdateButton();
                _ticks.Add((box, row));
                Place(box, r, 0);
            }
            Place(new TextBlock { Text = BookText.Label(row.Field), Style = Resource<Style>("BodyStrongTextBlockStyle") }, r, 1);

            var current = new StackPanel { Spacing = 2 };
            current.Children.Add(row.Field == BookField.Cover ? CoverCell(row.Current, null) : TextCell(row.Current));
            if (row.Edited) current.Children.Add(new TextBlock { Text = UpdateText.Mark(_editor), Style = Resource<Style>("PillTextStyle") });
            Place(current, r, 2);

            Place(row.Same
                ? Quiet(UpdateText.Same)
                : row.Field == BookField.Cover
                    ? CoverCell(null, comparison.IncomingCoverThumbnailUrl)
                    : TextCell(row.Incoming), r, 3);
        }
    }

    private void Place(FrameworkElement element, int row, int column)
    {
        Grid.SetRow(element, row);
        Grid.SetColumn(element, column);
        Table.Children.Add(element);
    }

    private static TextBlock Heading(string text) => new()
    {
        Text = text,
        Style = Resource<Style>("CaptionSecondaryStyle"),
        TextWrapping = TextWrapping.Wrap,
    };

    private static TextBlock Quiet(string text) => new() { Text = text, Style = Resource<Style>("SecondaryTextStyle") };

    private static TextBlock TextCell(string? value) => string.IsNullOrWhiteSpace(value)
        ? Quiet(UpdateText.NotSet)
        : new TextBlock
        {
            Text = value,
            MaxLines = 3,
            TextTrimming = TextTrimming.CharacterEllipsis,
            TextWrapping = TextWrapping.Wrap,
            Style = Resource<Style>("BodyTextBlockStyle"),
        };

    private FrameworkElement CoverCell(string? path, string? thumbnailUrl)
    {
        if (path is null && thumbnailUrl is null) return Quiet(UpdateText.NotSet);
        var image = new Image { Stretch = Stretch.UniformToFill };
        var frame = new Border
        {
            Width = ThumbWidth,
            Height = ThumbWidth * 1.5,
            Style = Resource<Style>("ThumbFrameStyle"),
            Child = image,
        };
        AutomationProperties.SetAccessibilityView(frame, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        _ = LoadCellCoverAsync(image, path, thumbnailUrl);
        return frame;
    }

    private async Task LoadCellCoverAsync(Image image, string? path, string? thumbnailUrl)
    {
        try
        {
            if (path is not null)
            {
                image.Source = await Covers.LoadAsync(path, ThumbWidth);
            }
            else if (thumbnailUrl is not null
                     && await Session.Journal.SearchThumbnailAsync(_userId, thumbnailUrl) is { } bytes)
            {
                image.Source = await Covers.FromBytesAsync(bytes, ThumbWidth);
            }
        }
        catch (CoreException ex)
        {
            StartupLog.Step($"No cover to compare: {ex.UserMessage()}");
        }
    }

    private List<FieldComparison> Ticked() => _ticks.Where(t => t.Box.IsChecked == true).Select(t => t.Row).ToList();

    private void UpdateButton()
    {
        var ticked = Ticked();
        var replaced = UpdateText.ReplacedEdits(ticked);
        PrimaryButtonText = UpdateText.Button(_editor, ticked.Count, replaced.Count);
        IsPrimaryButtonEnabled = _match is not null && ticked.Count > 0;
        PrimaryButtonStyle = Resource<Style>(replaced.Count > 0 ? "DestructiveButtonStyle" : "PrimaryButtonStyle");
        if (UpdateText.Warning(_editor, replaced) is { } warning)
        {
            var opening = !Warning.IsOpen;
            Warning.Title = warning;
            Warning.Message = UpdateText.WarningMore(_editor);
            if (opening) ScreenReader.Open(Warning);
        }
        else
        {
            Warning.IsOpen = false;
        }
    }

    private async void OnApply(ContentDialog sender, ContentDialogButtonClickEventArgs args)
    {
        if (_match is not { } match)
        {
            args.Cancel = true;
            return;
        }
        var deferral = args.GetDeferral();
        var fields = Ticked().Select(r => r.Field).ToArray();
        IsPrimaryButtonEnabled = false;
        SetChoicesEnabled(false);
        AskingText.Text = "Updating…";
        Asking.Visibility = Visibility.Visible;
        try
        {
            Updated = await Session.Journal.ApplySourceMatchAsync(_userId, match, fields);
        }
        catch (CoreException ex)
        {
            args.Cancel = true;
            ShowError("Couldn't update", ex.UserMessage());
            IsPrimaryButtonEnabled = true;
        }
        finally
        {
            SetChoicesEnabled(true);
            Asking.Visibility = Visibility.Collapsed;
            deferral.Complete();
        }
    }

    private void ShowOutcome(string text)
    {
        Outcome.Text = text;
        Outcome.Visibility = Visibility.Visible;
    }

    private void ShowError(string title, string message)
    {
        Problem.Title = title;
        Problem.Message = message;
        ScreenReader.Open(Problem);
    }

    private static T Resource<T>(string key) => (T)Application.Current.Resources[key];
}

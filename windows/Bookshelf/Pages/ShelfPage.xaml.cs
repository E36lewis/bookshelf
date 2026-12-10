using Bookshelf.Controls;
using Bookshelf.Core;
using Bookshelf.Ffi;
using Bookshelf.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Navigation;
using Windows.System;
using DispatcherQueuePriority = Microsoft.UI.Dispatching.DispatcherQueuePriority;

namespace Bookshelf.Pages;

public sealed partial class ShelfPage : BookshelfPage
{
    private bool _listening;
    private (ShelfView? View, string Query, Shelf Shelf, Microsoft.UI.Xaml.Media.FontFamily Font)? _shown;

    private List<(YearRow? Year, List<EntryItem> Items)> _sections = [];
    private int _columns = 3;
    private double _gridWidth;
    private string? _opened;

    public ShelfPage()
    {
        InitializeComponent();
        Keys.Add(this, VirtualKey.Z, VirtualKeyModifiers.Control, () => _ = Shell.UndoRemoveAsync(), exceptWhileTyping: true);
        CharacterReceived += OnCharacterReceived;
    }

    protected override async void OnNavigatedTo(NavigationEventArgs e)
    {
        base.OnNavigatedTo(e);
        if (!_listening)
        {
            Session.ShelvesChanged += Show;
            Session.SearchChanged += Show;
            _listening = true;
        }
        Show();
        var back = e.NavigationMode == NavigationMode.Back ? _opened : null;
        if (back is { } returning) DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () => FocusCard(returning));
        try
        {
            await Session.RefreshShelvesAsync();
        }
        catch (CoreException)
        {
            return;
        }
        if (back is { } again && Frame?.Content == this) DispatcherQueue.TryEnqueue(DispatcherQueuePriority.Low, () => FocusCard(again));
    }

    protected override void OnNavigatedFrom(NavigationEventArgs e)
    {
        base.OnNavigatedFrom(e);
        Session.ShelvesChanged -= Show;
        Session.SearchChanged -= Show;
        _listening = false;
    }

    internal void Show()
    {
        var shelf = Session.CurrentShelf;
        var view = Session.ViewOf(shelf);
        if (_shown == (view, Session.Query, shelf, Look.Heading)) return;
        _shown = (view, Session.Query, shelf, Look.Heading);

        Heading.Text = ShelfText.Heading(shelf);
        Heading.FontFamily = Look.Heading;
        EmptyTitle.FontFamily = Look.Heading;
        if (view is null)
        {
            CountLine.Text = "";
            _sections = [];
            Entries.ItemsSource = null;
            EmptyState.Visibility = Visibility.Collapsed;
            return;
        }

        var sections = new List<(YearRow? Year, List<EntryItem> Items)>();
        var all = new List<EntryItem>();
        foreach (var row in view.Rows)
        {
            switch (row)
            {
                case ShelfRow.YearHeading heading when !Session.IsSearching:
                    sections.Add((new YearRow(heading.Year, heading.Label), new List<EntryItem>()));
                    break;
                case ShelfRow.Entry entry when Session.Matches(entry.Item):
                    var item = new EntryItem(entry.Item);
                    if (sections.Count == 0) sections.Add((null, new List<EntryItem>()));
                    sections[^1].Items.Add(item);
                    all.Add(item);
                    break;
            }
        }
        for (var i = 0; i < all.Count; i++)
        {
            all[i].Position = i + 1;
            all[i].SetSize = all.Count;
        }
        _sections = sections.Where(s => s.Items.Count > 0).ToList();

        var count = Session.IsSearching ? ShelfText.Matches(all.Count) : view.CountLine;
        if (count != CountLine.Text)
        {
            CountLine.Text = count;
            ScreenReader.LiveRegionChanged(CountLine);
        }
        LayOutRows();

        var empty = all.Count == 0;
        EmptyState.Visibility = empty ? Visibility.Visible : Visibility.Collapsed;
        Entries.Visibility = empty ? Visibility.Collapsed : Visibility.Visible;
        if (empty && Session.IsSearching)
        {
            EmptyGlyph.Glyph = "";
            EmptyTitle.Text = "No matches";
            EmptyText.Text = ShelfText.NoMatches(Session.Query);
            EmptyAddButton.Visibility = Visibility.Collapsed;
        }
        else if (empty)
        {
            EmptyGlyph.Glyph = "";
            EmptyTitle.Text = "Nothing here yet";
            EmptyText.Text = ShelfText.Empty(shelf);
            EmptyAddButton.Visibility = Visibility.Visible;
        }
    }

    private void LayOutRows()
    {
        var rows = new List<object>();
        foreach (var (year, items) in _sections)
        {
            if (year is not null) rows.Add(year);
            for (var i = 0; i < items.Count; i += _columns)
            {
                rows.Add(new CardRow(items.GetRange(i, Math.Min(_columns, items.Count - i))));
            }
        }
        Heights.Reset();
        Entries.ItemsSource = rows;
    }

    private CardHeights Heights => (CardHeights)Resources["Heights"];

    private void OnEntriesSizeChanged(object sender, SizeChangedEventArgs e)
    {
        var columns = CardRowLayout.Columns(e.NewSize.Width);
        var widthChanged = Math.Abs(e.NewSize.Width - _gridWidth) > 0.5;
        _gridWidth = e.NewSize.Width;
        if (columns != _columns)
        {
            _columns = columns;
            if (_sections.Count > 0) LayOutRows();
        }
        else if (widthChanged)
        {
            Heights.Reset();
        }
    }

    private void FocusCard(string id)
    {
        if (Entries.ItemsSource is not List<object> rows) return;
        for (var r = 0; r < rows.Count; r++)
        {
            if (rows[r] is not CardRow row) continue;
            var i = row.Cards.FindIndex(c => c.SummaryId == id);
            if (i < 0) continue;
            if (Entries.GetOrCreateElement(r) is ItemsRepeater cards && cards.GetOrCreateElement(i) is Control card)
            {
                card.StartBringIntoView();
                card.Focus(FocusState.Programmatic);
            }
            return;
        }
    }

    private void OnCardClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string id })
        {
            _opened = id;
            Frame.Navigate(typeof(BookPage), id, new DrillInNavigationTransitionInfo());
        }
    }

    private void OnAddBook(object sender, RoutedEventArgs e) => _ = Shell.AddBookAsync();

    private void OnCharacterReceived(UIElement sender, CharacterReceivedRoutedEventArgs args)
    {
        var c = args.Character;
        if (char.IsControl(c) || char.IsWhiteSpace(c) || Keys.IsTyping(XamlRoot) || DialogHost.IsOpen) return;
        args.Handled = true;
        Shell.StartSearch(c);
    }
}

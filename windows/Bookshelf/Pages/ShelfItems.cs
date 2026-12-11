using System.ComponentModel;
using System.Globalization;
using Bookshelf.Core;
using Bookshelf.Ffi;
using Bookshelf.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Bookshelf.Pages;

public sealed class EntryItem : INotifyPropertyChanged
{
    public const int CoverWidth = 104;

    private readonly string? _coverPath;
    private ImageSource? _cover;
    private bool _coverAsked;

    public EntryItem(ShelfEntry entry)
    {
        SummaryId = entry.SummaryId;
        Title = entry.Title;
        Author = entry.Author ?? "";
        Meta = entry.Meta;
        MetaCaps = entry.Meta.ToUpper(CultureInfo.CurrentCulture);
        Excerpt = entry.Excerpt;
        EmptyNote = entry.Excerpt.Length == 0 ? entry.EmptyNote ?? "" : "";
        _coverPath = entry.CoverPath;
        Initial = Title.TrimStart().Length > 0 ? char.ToUpperInvariant(Title.TrimStart()[0]).ToString() : "";
        IsEdited = entry.IsEdited;
        var by = Author.Length > 0 ? $"By {Author}" : "";
        var edited = IsEdited ? BookText.EditedByYou : "";
        AutomationName = string.Join(". ", new[] { Title, by, edited, Meta, Excerpt.Length > 0 ? Excerpt : EmptyNote }
            .Select(s => s.TrimEnd('.', ' ')).Where(s => s.Length > 0));
    }

    public event PropertyChangedEventHandler? PropertyChanged;

    public string SummaryId { get; }
    public string Title { get; }
    public string Author { get; }
    public string Meta { get; }

    public string MetaCaps { get; }

    public string Excerpt { get; }
    public string EmptyNote { get; }

    public string Initial { get; }

    public string AutomationName { get; }

    public bool IsEdited { get; }

    public string EditedName => BookText.EditedByYou;

    public Visibility EditedVisibility => IsEdited ? Visibility.Visible : Visibility.Collapsed;

    public int Position { get; set; }

    public int SetSize { get; set; }

    public FontFamily HeadingFont => Look.Heading;
    public Visibility AuthorVisibility => Visible(Author);
    public Visibility MetaVisibility => Visible(Meta);
    public Visibility ExcerptVisibility => Visible(Excerpt);
    public Visibility EmptyNoteVisibility => Visible(EmptyNote);

    public ImageSource? Cover
    {
        get
        {
            if (!_coverAsked)
            {
                _coverAsked = true;
                LoadCover();
            }
            return _cover;
        }
    }

    public Visibility PlaceholderVisibility => _cover is null ? Visibility.Visible : Visibility.Collapsed;

    private async void LoadCover()
    {
        if (_coverPath is null) return;
        var cover = await Covers.LoadAsync(_coverPath, CoverWidth);
        if (cover is null) return;
        _cover = cover;
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(Cover)));
        PropertyChanged?.Invoke(this, new PropertyChangedEventArgs(nameof(PlaceholderVisibility)));
    }

    public override string ToString() => AutomationName;

    private static Visibility Visible(string text) => text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
}

public sealed class YearRow(int year, string label)
{
    public string YearText { get; } = year.ToString(CultureInfo.InvariantCulture);
    public string Label { get; } = label;
    public FontFamily HeadingFont => Look.Heading;

    public override string ToString() => $"{YearText}, {Label}";
}

public sealed class CardRow(List<EntryItem> cards)
{
    public List<EntryItem> Cards { get; } = cards;
}

public sealed partial class ShelfRowTemplates : DataTemplateSelector
{
    public DataTemplate? Year { get; set; }
    public DataTemplate? Cards { get; set; }

    protected override DataTemplate SelectTemplateCore(object item) => (item is YearRow ? Year : Cards)!;

    protected override DataTemplate SelectTemplateCore(object item, DependencyObject container) => SelectTemplateCore(item);
}

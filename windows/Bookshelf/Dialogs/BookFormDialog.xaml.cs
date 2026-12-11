using Bookshelf.Core;
using Bookshelf.Ffi;
using Bookshelf.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.Windows.Storage.Pickers;

namespace Bookshelf.Dialogs;

public sealed partial class BookFormDialog : ContentDialog
{
    private const int CoverWidth = 112;

    private static readonly string[] ImageTypes = [".jpg", ".jpeg", ".png", ".gif", ".webp"];

    private readonly string _userId;
    private readonly BookInfo? _book;
    private CoverChange _cover = new CoverChange.Keep();
    private bool _showingCover;

    private BookFormDialog(string userId, BookInfo? book, BookForm form)
    {
        InitializeComponent();
        _userId = userId;
        _book = book;
        Title = book is null ? "Add the book by hand" : "Edit details";
        PrimaryButtonText = book is null ? "Add" : "Save";
        Note.Text = book is null
            ? "Only the title is needed. The rest can wait."
            : "Changes this book for everyone who uses Bookshelf on this computer.";
        Explainer.Visibility = book is null ? Visibility.Collapsed : Visibility.Visible;
        foreach (var (box, field) in Fields)
        {
            var label = BookText.FormLabel(field, book);
            box.Header = label;
            AutomationProperties.SetName(box, label);
        }
        TitleBox.Text = form.Title;
        SubtitleBox.Text = form.Subtitle;
        AuthorBox.Text = form.Author;
        PublisherBox.Text = form.Publisher;
        YearBox.Text = form.Year;
        PagesBox.Text = form.Pages;
        IsbnBox.Text = form.Isbn;
        AboutBox.Text = form.Description;
        CoverInitial.FontFamily = Look.Heading;
        CoverInitial.Text = Initial(form.Title);
        TitleBox.TextChanged += (_, _) => CoverInitial.Text = Initial(TitleBox.Text);
        Opened += (_, _) => TitleBox.Focus(FocusState.Programmatic);
        ShowCover(null);
        if (book?.CoverPath is { } path) _ = ShowSavedCoverAsync(path);
    }

    internal BookInfo? Saved { get; private set; }

    private (TextBox Box, BookField Field)[] Fields =>
    [
        (TitleBox, BookField.Title),
        (SubtitleBox, BookField.Subtitle),
        (AuthorBox, BookField.Author),
        (PublisherBox, BookField.Publisher),
        (YearBox, BookField.PublishedDate),
        (PagesBox, BookField.PageCount),
        (IsbnBox, BookField.Isbn),
        (AboutBox, BookField.Description),
    ];

    internal static async Task<BookInfo?> AddAsync(string userId, BookForm start)
    {
        var dialog = new BookFormDialog(userId, null, start);
        await DialogHost.ShowAsync(dialog);
        return dialog.Saved;
    }

    internal static async Task<BookInfo?> EditAsync(string userId, BookInfo book)
    {
        var dialog = new BookFormDialog(userId, book, BookForm.From(book));
        await DialogHost.ShowAsync(dialog);
        return dialog.Saved;
    }

    private static string Initial(string title) =>
        title.TrimStart().Length > 0 ? char.ToUpperInvariant(title.TrimStart()[0]).ToString() : "";

    private BookForm ReadForm() => new(
        TitleBox.Text, SubtitleBox.Text, AuthorBox.Text, PublisherBox.Text,
        YearBox.Text, PagesBox.Text, IsbnBox.Text, AboutBox.Text);

    private async void OnSave(ContentDialog sender, ContentDialogButtonClickEventArgs args)
    {
        var deferral = args.GetDeferral();
        try
        {
            var form = ReadForm();
            if (form.Problem is { } problem)
            {
                args.Cancel = true;
                ShowProblem(problem);
                return;
            }
            IsPrimaryButtonEnabled = false;
            var edit = form.ToEdit(_cover);
            var journal = MainWindow.Instance.Session.Journal;
            Saved = _book is { } book
                ? await journal.EditBookAsync(_userId, book.Id, edit)
                : await journal.AddBookAsync(_userId, edit);
        }
        catch (CoreException ex)
        {
            args.Cancel = true;
            ShowProblem(ex.UserMessage());
        }
        finally
        {
            IsPrimaryButtonEnabled = true;
            deferral.Complete();
        }
    }

    private async void OnChooseCover(object sender, RoutedEventArgs e)
    {
        var picker = new FileOpenPicker(MainWindow.Instance.AppWindow.Id)
        {
            CommitButtonText = "Use as cover",
            SuggestedStartLocation = PickerLocationId.PicturesLibrary,
        };
        foreach (var type in ImageTypes) picker.FileTypeFilter.Add(type);
        var picked = await picker.PickSingleFileAsync();
        if (picked?.Path is not { Length: > 0 } path) return;
        var image = await Covers.PickedAsync(path, CoverWidth);
        if (image is null)
        {
            CoverState.Text = "Bookshelf can't use that image. Pick a JPEG, PNG, GIF or WebP file of up to 20 MB.";
            return;
        }
        _cover = new CoverChange.FromFile(path);
        ShowCover(image);
        CoverState.Text = "New cover chosen.";
    }

    private void OnNoCover(object sender, RoutedEventArgs e)
    {
        if (_cover is CoverChange.Remove && _book?.CoverPath is { } path)
        {
            _cover = new CoverChange.Keep();
            CoverState.Text = "";
            _ = ShowSavedCoverAsync(path);
            return;
        }
        _cover = new CoverChange.Remove();
        ShowCover(null);
        CoverState.Text = "No cover.";
    }

    private async Task ShowSavedCoverAsync(string path)
    {
        var image = await Covers.LoadAsync(path, CoverWidth);
        if (_cover is CoverChange.Keep) ShowCover(image);
    }

    private void ShowCover(ImageSource? image)
    {
        _showingCover = image is not null;
        CoverImage.Source = image;
        CoverStandIn.Visibility = _showingCover ? Visibility.Collapsed : Visibility.Visible;
        var canUndo = _cover is CoverChange.Remove && _book?.CoverPath is not null;
        NoCover.Content = canUndo ? "Keep the old cover" : "No cover";
        AutomationProperties.SetName(NoCover, (string)NoCover.Content);
        NoCover.Visibility = _showingCover || canUndo ? Visibility.Visible : Visibility.Collapsed;
    }

    private void ShowProblem(string message)
    {
        Problem.Title = "Couldn't save";
        Problem.Message = message;
        ScreenReader.Open(Problem);
    }
}

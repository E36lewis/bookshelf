using Bookshelf.Ffi;
using Bookshelf.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Bookshelf.Dialogs;

internal static class EditHistoryDialog
{
    public static async Task ShowAsync(string userId, string bookId, DateFormat format)
    {
        if (DialogHost.IsOpen) return;
        var lines = await MainWindow.Instance.Session.Journal.BookHistoryAsync(userId, bookId, format);
        var dialog = new ContentDialog
        {
            Title = "Edit history",
            Content = lines.Length == 0 ? NothingYet() : (UIElement)List(lines),
            CloseButtonText = "Close",
            DefaultButton = ContentDialogButton.Close,
        };
        await DialogHost.ShowAsync(dialog);
    }

    private static ListView List(HistoryLine[] lines)
    {
        var list = new ListView
        {
            SelectionMode = ListViewSelectionMode.None,
            IsItemClickEnabled = false,
            MaxHeight = 420,
            MinWidth = 320,
        };
        AutomationProperties.SetAutomationId(list, "EditHistoryList");
        AutomationProperties.SetName(list, "Changes, newest first");
        foreach (var line in lines) list.Items.Add(Row(line));
        return list;
    }

    private static ListViewItem Row(HistoryLine line)
    {
        var text = new StackPanel { Spacing = 2, Padding = new Thickness(0, 6, 0, 6) };
        text.Children.Add(new TextBlock
        {
            Text = line.Text,
            Style = Resource<Style>("BodyTextBlockStyle"),
            TextWrapping = TextWrapping.Wrap,
        });
        text.Children.Add(new TextBlock { Text = line.Day, Style = Resource<Style>("CaptionSecondaryStyle") });
        var item = new ListViewItem { Content = text, HorizontalContentAlignment = HorizontalAlignment.Stretch };
        AutomationProperties.SetName(item, $"{line.Text}, {line.Day}");
        return item;
    }

    private static TextBlock NothingYet() => new()
    {
        Text = "No changes yet.",
        Style = Resource<Style>("SecondaryTextStyle"),
        TextWrapping = TextWrapping.Wrap,
    };

    private static T Resource<T>(string key) => (T)Application.Current.Resources[key];
}

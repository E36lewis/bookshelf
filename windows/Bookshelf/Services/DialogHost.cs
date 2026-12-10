using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Bookshelf.Services;

internal static class DialogHost
{
    public static bool IsOpen { get; private set; }

    public static async Task<ContentDialogResult> ShowAsync(ContentDialog dialog)
    {
        if (IsOpen || MainWindow.Instance.Content is not FrameworkElement root) return ContentDialogResult.None;
        dialog.XamlRoot = root.XamlRoot;
        dialog.RequestedTheme = root.ActualTheme;
        dialog.Style ??= (Style)Application.Current.Resources["DefaultContentDialogStyle"];
        var primary = dialog.DefaultButton == ContentDialogButton.Primary ? "PrimaryButtonStyle" : "PillButtonStyle";
        dialog.PrimaryButtonStyle ??= (Style)Application.Current.Resources[primary];
        dialog.SecondaryButtonStyle ??= (Style)Application.Current.Resources["PillButtonStyle"];
        dialog.CloseButtonStyle ??= (Style)Application.Current.Resources["PillButtonStyle"];
        IsOpen = true;
        try
        {
            return await dialog.ShowAsync();
        }
        finally
        {
            IsOpen = false;
        }
    }

    public static Task<ContentDialogResult> MessageAsync(string title, string message) =>
        ShowAsync(new ContentDialog
        {
            Title = title,
            Content = new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true },
            CloseButtonText = "OK",
            DefaultButton = ContentDialogButton.Close,
        });
}

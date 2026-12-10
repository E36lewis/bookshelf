using Bookshelf.Core;
using Bookshelf.Ffi;
using Bookshelf.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Bookshelf.Dialogs;

internal static class ShortcutsDialog
{
    public static async Task ShowAsync()
    {
        var list = new StackPanel { Spacing = 2, Padding = new Thickness(0, 0, 16, 0) };
        foreach (var group in BookshelfFfiMethods.Shortcuts(Platform.Windows))
        {
            var heading = new TextBlock
            {
                Text = group.Title,
                Style = Resource<Style>("BodyStrongTextBlockStyle"),
                Margin = new Thickness(0, list.Children.Count == 0 ? 0 : 16, 0, 4),
            };
            AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
            list.Children.Add(heading);
            foreach (var shortcut in group.Items)
            {
                if (shortcut.Accel is not Accel.Keys) continue;
                list.Children.Add(Row(shortcut.Title, ShortcutKeys.FindAll(shortcut.Title)));
            }
        }

        var dialog = new ContentDialog
        {
            Title = "Keyboard shortcuts",
            Content = Scroller(list),
            CloseButtonText = "Close",
            DefaultButton = ContentDialogButton.Close,
        };
        await DialogHost.ShowAsync(dialog);
    }

    private static ScrollViewer Scroller(UIElement list)
    {
        var scroller = new ScrollViewer { Content = list, MaxHeight = 520 };
        AutomationProperties.SetAutomationId(scroller, "ShortcutsList");
        return scroller;
    }

    private static Grid Row(string title, IReadOnlyList<KeyCombo> combos)
    {
        var row = new Grid { ColumnSpacing = 24, MinHeight = 32 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var name = new TextBlock { Text = title, VerticalAlignment = VerticalAlignment.Center, TextWrapping = TextWrapping.Wrap };
        AutomationProperties.SetName(name, $"{title}: {string.Join(" or ", combos.Select(ShortcutKeys.Label))}");
        row.Children.Add(name);

        var keys = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4, VerticalAlignment = VerticalAlignment.Center };
        foreach (var combo in combos)
        {
            if (keys.Children.Count > 0)
            {
                keys.Children.Add(new TextBlock
                {
                    Text = "or",
                    Style = Resource<Style>("CaptionTextBlockStyle"),
                    VerticalAlignment = VerticalAlignment.Center,
                    Margin = new Thickness(4, 0, 4, 0),
                });
            }
            AddKeyCaps(keys, combo);
        }
        Grid.SetColumn(keys, 1);
        AutomationProperties.SetAccessibilityView(keys, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        row.Children.Add(keys);
        return row;
    }

    private static void AddKeyCaps(StackPanel keys, KeyCombo combo)
    {
        foreach (var key in ShortcutKeys.Keys(combo))
        {
            keys.Children.Add(new Border
            {
                Style = Resource<Style>("KeyCapStyle"),
                Child = new TextBlock
                {
                    Text = key,
                    Style = Resource<Style>("CaptionTextBlockStyle"),
                    HorizontalAlignment = HorizontalAlignment.Center,
                },
            });
        }
    }

    private static T Resource<T>(string key) => (T)Application.Current.Resources[key];
}

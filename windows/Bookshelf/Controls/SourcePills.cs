using Bookshelf.Core;
using Bookshelf.Ffi;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;

namespace Bookshelf.Controls;

internal static class SourcePills
{
    public static FrameworkElement? Marker(SourceMarker marker) => marker switch
    {
        SourceMarker.Dot => new Ellipse { Style = Resource("MarkerDotStyle") },
        SourceMarker.Square => new Rectangle { Style = Resource("MarkerSquareStyle") },
        SourceMarker.Outline => new Ellipse { Style = Resource("MarkerRingStyle") },
        _ => null,
    };

    public static FrameworkElement? Marker(BookSource source) => Marker(BookshelfFfiMethods.BookSourceMarker(source));

    public static Border From(BookSource source) =>
        Pill(Marker(source), Text(BookshelfFfiMethods.BookSourcePill(source), "PillTextStyle"));

    public static Border Edited(string words) => Pill(Pencil(), [Text(words, "FilledPillTextStyle")], filled: true);

    public static Button EditedButton(string words, RoutedEventHandler showHistory)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        row.Children.Add(Pencil());
        row.Children.Add(Text(words, "FilledPillTextStyle"));
        var button = new Button { Content = row, Style = Resource("FilledPillButtonStyle") };
        AutomationProperties.SetAutomationId(button, "EditorsButton");
        AutomationProperties.SetName(button, $"{words}: show the edit history");
        AutomationProperties.SetHelpText(button, "Shows the edit history: who changed this book's details, and when");
        ToolTipService.SetToolTip(button, "Show the edit history");
        button.Click += showHistory;
        return button;
    }

    private static FontIcon Pencil()
    {
        var pencil = new FontIcon { Glyph = "\uE70F", Style = Resource("FilledPillIconStyle") };
        AutomationProperties.SetAccessibilityView(pencil, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        return pencil;
    }

    public static Border Status(SourceStatus status)
    {
        FrameworkElement? lead = status.State is SourceState.Searching
            ? new ProgressRing { IsActive = true, Width = 12, Height = 12, MinWidth = 0, MinHeight = 0 }
            : Marker(status.Source);
        if (lead is not null) AutomationProperties.SetAccessibilityView(lead, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        var state = Text(SourceText.State(status.State), "PillQuietTextStyle");
        if (status.State is SourceState.Unavailable unavailable)
        {
            ToolTipService.SetToolTip(state, unavailable.Message);
            AutomationProperties.SetName(state, unavailable.Message);
        }
        return Pill(lead, Text(SourceText.Name(status.Source), "PillTextStyle"), state);
    }

    public static Border Pill(FrameworkElement? lead, params TextBlock[] texts) => Pill(lead, texts, filled: false);

    private static Border Pill(FrameworkElement? lead, TextBlock[] texts, bool filled)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 6 };
        if (lead is not null) row.Children.Add(lead);
        foreach (var text in texts) row.Children.Add(text);
        return new Border { Style = Resource(filled ? "FilledPillStyle" : "PillStyle"), Child = row };
    }

    private static TextBlock Text(string text, string style) => new() { Text = text, Style = Resource(style) };

    private static Style Resource(string key) => (Style)Application.Current.Resources[key];
}

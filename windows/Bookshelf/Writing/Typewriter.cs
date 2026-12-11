using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.UI.ViewManagement;

namespace Bookshelf.Writing;

internal sealed class Typewriter(RichEditBox box)
{
    private readonly UISettings _ui = new();
    private ScrollViewer? _scroller;
    private int _logged;

    public bool LogScrolls { get; set; }

    public void CenterCaret()
    {
        if (Scroller is not { ViewportHeight: > 0 } scroller || CaretY() is not { } y) return;
        var target = Math.Clamp(y - scroller.ViewportHeight / 2, 0, scroller.ScrollableHeight);
        if (Math.Abs(target - scroller.VerticalOffset) < 4) return;
        Note($"caret {y:F0} px into the text, the page shows {scroller.VerticalOffset:F0} to " +
            $"{scroller.VerticalOffset + scroller.ViewportHeight:F0} (of {scroller.ScrollableHeight + scroller.ViewportHeight:F0}); scrolling to {target:F0}");
        scroller.ChangeView(null, target, null, disableAnimation: !_ui.AnimationsEnabled);
    }

    public void KeepClear(double lines, double linePitch)
    {
        if (Scroller is not { ViewportHeight: > 0 } scroller || CaretLine(linePitch) is not { } line) return;
        var room = lines * (linePitch > 0 ? linePitch : line.Height);
        var (top, bottom) = (line.Top - room, line.Top + line.Height + room);
        if (bottom - top > scroller.ViewportHeight) return;
        var target = scroller.VerticalOffset;
        if (bottom > target + scroller.ViewportHeight) target = bottom - scroller.ViewportHeight;
        else if (top < target) target = top;
        target = Math.Clamp(target, 0, scroller.ScrollableHeight);
        if (Math.Abs(target - scroller.VerticalOffset) < 1) return;
        scroller.ChangeView(null, target, null, disableAnimation: true);
    }

    public (double Above, double Below)? Room(double linePitch)
    {
        if (Scroller is not { ViewportHeight: > 0 } scroller || CaretLine(linePitch) is not { } line) return null;
        var pitch = linePitch > 0 ? linePitch : line.Height;
        var above = (line.Top - scroller.VerticalOffset) / pitch;
        var below = (scroller.VerticalOffset + scroller.ViewportHeight - line.Top - line.Height) / pitch;
        return (above, below);
    }

    private void Note(string what)
    {
        if (!LogScrolls || _logged >= 12) return;
        _logged++;
        StartupLog.Step($"Typewriter: {what}");
    }

    private void OnViewChanged(object? sender, ScrollViewerViewChangedEventArgs e)
    {
        if (e.IsIntermediate || !LogScrolls || _logged >= 12 || _scroller is not { } scroller) return;
        Note($"settled at {scroller.VerticalOffset:F0}; caret {CaretY():F0} px into the text");
    }

    private double? CaretY() => CaretLine() is { } line ? line.Top + line.Height / 2 : null;

    private (double Top, double Height)? CaretLine(double linePitch = 0)
    {
        box.Document.Selection.GetRect(PointOptions.ClientCoordinates, out var rect, out _);
        if (rect.Height <= 0) return null;
        var height = linePitch > 0 ? Math.Min(rect.Height, 2 * linePitch) : rect.Height;
        return (rect.Y, height);
    }

    private ScrollViewer? Scroller
    {
        get
        {
            if (_scroller is not null) return _scroller;
            _scroller = Find<ScrollViewer>(box);
            if (_scroller is not null) _scroller.ViewChanged += OnViewChanged;
            return _scroller;
        }
    }

    private static T? Find<T>(DependencyObject parent) where T : DependencyObject
    {
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
        {
            var child = VisualTreeHelper.GetChild(parent, i);
            if (child is T found) return found;
            if (Find<T>(child) is { } deeper) return deeper;
        }
        return null;
    }
}

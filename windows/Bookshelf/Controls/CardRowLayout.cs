using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace Bookshelf.Controls;

public sealed partial class CardHeights
{
    private double _tallest;

    public event Action? Changed;

    public double Tallest => _tallest;

    public bool Offer(double height)
    {
        if (height <= _tallest + 0.5) return false;
        _tallest = height;
        Changed?.Invoke();
        return true;
    }

    public void Reset()
    {
        _tallest = 0;
        Changed?.Invoke();
    }
}

public sealed partial class CardRowLayout : NonVirtualizingLayout
{
    public const double Gap = 16;

    public const double MinCardWidth = 180;

    private CardHeights? _heights;

    public static int Columns(double width)
    {
        var columns = width >= 600 ? 3 : width >= 400 ? 2 : 1;
        while (columns > 1 && CardWidth(width, columns) < MinCardWidth) columns--;
        return columns;
    }

    public static double CardWidth(double width, int columns) => Math.Max(0, (width - Gap * (columns - 1)) / columns);

    public CardHeights? Heights
    {
        get => _heights;
        set
        {
            if (_heights is not null) _heights.Changed -= InvalidateMeasure;
            _heights = value;
            if (_heights is not null) _heights.Changed += InvalidateMeasure;
            InvalidateMeasure();
        }
    }

    protected override Size MeasureOverride(NonVirtualizingLayoutContext context, Size availableSize)
    {
        var children = context.Children;
        if (children.Count == 0 || double.IsInfinity(availableSize.Width)) return new Size(0, 0);
        var width = CardWidth(availableSize.Width, Math.Max(Columns(availableSize.Width), children.Count));
        var height = 0.0;
        foreach (var child in children)
        {
            child.Measure(new Size(width, double.PositiveInfinity));
            height = Math.Max(height, child.DesiredSize.Height);
        }
        _heights?.Offer(height);
        return new Size(availableSize.Width, Math.Max(height, _heights?.Tallest ?? 0));
    }

    protected override Size ArrangeOverride(NonVirtualizingLayoutContext context, Size finalSize)
    {
        var children = context.Children;
        if (children.Count == 0) return finalSize;
        var width = CardWidth(finalSize.Width, Math.Max(Columns(finalSize.Width), children.Count));
        var used = children.Count * width + (children.Count - 1) * Gap;
        var x = Math.Max(0, (finalSize.Width - used) / 2);
        foreach (var child in children)
        {
            child.Arrange(new Rect(x, 0, width, finalSize.Height));
            x += width + Gap;
        }
        return finalSize;
    }
}

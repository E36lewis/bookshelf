using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace Bookshelf.Controls;

public sealed partial class WrapPanel : Panel
{
    public double Spacing { get; set; } = 8;

    public double LineSpacing { get; set; } = 8;

    protected override Size MeasureOverride(Size availableSize)
    {
        foreach (var child in Children) child.Measure(new Size(availableSize.Width, double.PositiveInfinity));
        return Lay(availableSize.Width, arrange: false);
    }

    protected override Size ArrangeOverride(Size finalSize)
    {
        Lay(finalSize.Width, arrange: true);
        return finalSize;
    }

    private Size Lay(double width, bool arrange)
    {
        double x = 0, y = 0, line = 0, widest = 0;
        foreach (var child in Children)
        {
            if (child.Visibility == Visibility.Collapsed) continue;
            var size = child.DesiredSize;
            if (x > 0 && x + size.Width > width)
            {
                x = 0;
                y += line + LineSpacing;
                line = 0;
            }
            if (arrange) child.Arrange(new Rect(x, y, Math.Min(size.Width, width), size.Height));
            widest = Math.Max(widest, x + size.Width);
            x += size.Width + Spacing;
            line = Math.Max(line, size.Height);
        }
        return new Size(double.IsInfinity(width) ? widest : Math.Min(widest, width), y + line);
    }
}

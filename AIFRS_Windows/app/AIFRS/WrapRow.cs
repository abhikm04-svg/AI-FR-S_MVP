using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace AIFRS;

/// <summary>A row that carries on to the next line instead of running out of the window.</summary>
internal sealed partial class WrapRow : Panel
{
    public double Spacing { get; set; }

    protected override Size MeasureOverride(Size availableSize)
    {
        foreach (var child in Children)
        {
            child.Measure(new Size(availableSize.Width, double.PositiveInfinity));
        }

        return Lay(availableSize.Width, arrange: false);
    }

    protected override Size ArrangeOverride(Size finalSize)
    {
        Lay(finalSize.Width, arrange: true);
        return finalSize;
    }

    private Size Lay(double width, bool arrange)
    {
        var shown = Children.Where(c => c.Visibility == Visibility.Visible).ToList();
        double top = 0, widest = 0;
        for (var first = 0; first < shown.Count;)
        {
            var across = shown[first].DesiredSize.Width;
            var tall = shown[first].DesiredSize.Height;
            var next = first + 1;
            while (next < shown.Count && across + Spacing + shown[next].DesiredSize.Width <= width + 0.5)
            {
                across += Spacing + shown[next].DesiredSize.Width;
                tall = Math.Max(tall, shown[next].DesiredSize.Height);
                next++;
            }

            for (double left = 0; arrange && first < next; first++)
            {
                shown[first].Arrange(new Rect(left, top, shown[first].DesiredSize.Width, tall));
                left += shown[first].DesiredSize.Width + Spacing;
            }

            first = next;
            widest = Math.Max(widest, across);
            top += tall + Spacing;
        }

        return new Size(widest, Math.Max(0, top - Spacing));
    }
}

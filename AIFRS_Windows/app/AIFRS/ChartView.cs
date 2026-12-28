using AIFRS.Core;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.System;
using Point = Windows.Foundation.Point;

namespace AIFRS;

/// <summary>What a chart says about one of its places, in the plot's own coordinates.</summary>
/// <param name="Ring">The radius of the dot spoken of, which is then circled and the box put beside it.</param>
internal sealed record ChartReading(Point At, string Text, List<(Point At, Brush Colour)> Marks, bool Rule, double Ring = 0);

/// <summary>A chart drawn at the size it is given. Pointing at it, or the arrow keys, shows the
/// values beside the place.</summary>
internal abstract partial class ChartView : UserControl
{
    /// <summary>The width left of the plot for the axis's figures; amounts in rupees need more.</summary>
    protected double AxisRoom { get; init; } = 56;
    private const double RightRoom = 40;
    private const double FootRoom = 32;
    private const double PlotHeight = 300;

    private readonly Canvas _canvas = new() { Height = PlotHeight + FootRoom };
    private readonly Canvas _over = new() { IsHitTestVisible = false };
    private readonly string _readOutId;
    private int? _chosen;

    protected ChartView(string description, string id, string readOutId)
    {
        _readOutId = readOutId;
        AutomationProperties.SetAutomationId(this, id);
        AutomationProperties.SetName(this, description);
        AutomationProperties.SetHelpText(this, "Point at the chart, or use the left and right arrow keys, to read its values.");
        IsTabStop = true;
        UseSystemFocusVisuals = true;
        HorizontalContentAlignment = HorizontalAlignment.Stretch;
        // A background, so the pointer is seen between the lines too.
        var whole = new Grid { Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent) };
        whole.Children.Add(_canvas);
        whole.Children.Add(_over);
        Content = whole;

        whole.SizeChanged += (_, args) => Redraw(args.NewSize.Width);
        whole.PointerMoved += (_, args) => Point(args.GetCurrentPoint(whole));
        whole.PointerExited += (_, args) =>
        {
            // A mark inside the chart also reports the pointer leaving it: only leaving the chart counts.
            var at = args.GetCurrentPoint(whole).Position;
            if (at.X <= 0 || at.Y <= 0 || at.X >= whole.ActualWidth || at.Y >= whole.ActualHeight)
            {
                Choose(null, null);
            }
        };
        whole.PointerPressed += (_, _) => Focus(FocusState.Pointer);
        LostFocus += (_, _) => Choose(null, null);
        KeyDown += (_, args) =>
        {
            int? next = args.Key switch
            {
                VirtualKey.Right => Math.Min(Count - 1, (_chosen ?? -1) + 1),
                VirtualKey.Left => Math.Max(0, (_chosen ?? Count) - 1),
                VirtualKey.Home => 0,
                VirtualKey.End => Count - 1,
                _ => null,
            };
            if (next is null && args.Key != VirtualKey.Escape)
            {
                return;
            }

            args.Handled = true;
            Choose(Count == 0 ? null : next, null);
            // Said aloud for keys only: following the pointer, it would never stop talking.
            if (_chosen is { } place)
            {
                FrameworkElementAutomationPeer.FromElement(this)?.RaiseNotificationEvent(
                    AutomationNotificationKind.Other, AutomationNotificationProcessing.ImportantMostRecent,
                    Read(place).Text, "chart-values");
            }
        };
    }

    protected abstract int Count { get; }

    protected double PlotWidth { get; private set; }

    protected static double Tall => PlotHeight;

    /// <summary>Draws into a plot of <see cref="PlotWidth"/> by <see cref="Tall"/>, right of the axis room.</summary>
    protected abstract void Draw(Canvas canvas);

    /// <summary>The place pointed at, or none.</summary>
    protected abstract int? Nearest(Point inPlot);

    protected abstract ChartReading Read(int place);

    protected override AutomationPeer OnCreateAutomationPeer() => new ChartPeer(this);

    protected void Axes(Canvas canvas, IReadOnlyList<Tick> y, IReadOnlyList<Tick> x, double width)
    {
        foreach (var tick in y)
        {
            canvas.Children.Add(new Microsoft.UI.Xaml.Shapes.Line
            {
                X1 = AxisRoom, X2 = AxisRoom + width, Y1 = tick.Position, Y2 = tick.Position,
                Stroke = Theme.Line, StrokeThickness = 1,
            });
            Place(canvas, Ui.Muted(tick.Label), 4, tick.Position - 8);
        }

        foreach (var tick in x)
        {
            Place(canvas, Ui.Muted(tick.Label), AxisRoom + tick.Position - 30, PlotHeight + 10);
        }
    }

    protected static void Place(Canvas canvas, UIElement element, double left, double top)
    {
        Canvas.SetLeft(element, left);
        Canvas.SetTop(element, top);
        canvas.Children.Add(element);
    }

    private void Redraw(double width)
    {
        PlotWidth = Math.Max(60, width - AxisRoom - RightRoom);
        _canvas.Children.Clear();
        Draw(_canvas);
        Choose(_chosen, null);
    }

    private void Point(PointerPoint pointer)
    {
        if (Count > 0 && PlotWidth > 0)
        {
            var at = new Point(pointer.Position.X - AxisRoom, pointer.Position.Y);
            Choose(Nearest(at), pointer.Position);
        }
    }

    private void Choose(int? place, Point? pointer)
    {
        _chosen = place;
        _over.Children.Clear();
        if (place is not { } chosen)
        {
            return;
        }

        var reading = Read(chosen);
        if (reading.Rule)
        {
            _over.Children.Add(new Microsoft.UI.Xaml.Shapes.Line
            {
                X1 = AxisRoom + reading.At.X, X2 = AxisRoom + reading.At.X, Y1 = 0, Y2 = PlotHeight,
                Stroke = Theme.Line, StrokeThickness = 2,
            });
        }

        if (reading.Ring > 0)
        {
            var round = (reading.Ring * 2) + 8;
            Place(_over, new Ellipse { Width = round, Height = round, Stroke = Theme.Muted, StrokeThickness = 2 },
                AxisRoom + reading.At.X - (round / 2), reading.At.Y - (round / 2));
        }

        foreach (var (at, colour) in reading.Marks)
        {
            Place(_over, new Ellipse { Width = 10, Height = 10, Fill = colour }, AxisRoom + at.X - 5, at.Y - 5);
        }

        var tip = new Border
        {
            Padding = new Thickness(10, 6, 10, 8),
            CornerRadius = new CornerRadius(6),
            BorderThickness = new Thickness(1),
            BorderBrush = Theme.Line,
            Background = Theme.Card,
            MaxWidth = 340,
            Child = Ui.Text(reading.Text).Id(_readOutId),
        };
        tip.Measure(new Windows.Foundation.Size(tip.MaxWidth, double.PositiveInfinity));
        // Beside the dot it speaks of; on a line chart, beside the pointer.
        var from = reading.Ring > 0 || pointer is not { } pointed ? new Point(AxisRoom + reading.At.X, reading.At.Y) : pointed;
        var (left, top) = Charts.TipPlace(
            from.X, from.Y, tip.DesiredSize.Width, tip.DesiredSize.Height, PlotWidth + AxisRoom + RightRoom, PlotHeight + FootRoom);
        Place(_over, tip, left, top);
    }

    private sealed partial class ChartPeer(ChartView owner) : FrameworkElementAutomationPeer(owner)
    {
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Custom;

        protected override string GetLocalizedControlTypeCore() => "chart";
    }
}

internal sealed partial class LineChartView : ChartView
{
    private readonly LineChart _chart;
    private readonly Brush[] _palette;

    public LineChartView(LineChart chart, Brush[] palette)
        : base(chart.Description, "Chart", "ChartReadOut")
    {
        AxisRoom = chart.Rupees ? 104 : AxisRoom;
        _chart = chart;
        _palette = palette;
    }

    protected override int Count => Charts.Days(_chart.Series).Count;

    protected override void Draw(Canvas canvas)
    {
        var layout = Charts.Lines(_chart.Series, PlotWidth, Tall, _chart.Dotted, _chart.Rupees);
        Axes(canvas, layout.Y, layout.X, PlotWidth);
        for (var i = 0; i < layout.Lines.Count; i++)
        {
            var colour = _palette[i % _palette.Length];
            var points = new PointCollection();
            foreach (var point in layout.Lines[i].Points)
            {
                points.Add(new Windows.Foundation.Point(AxisRoom + point.X, point.Y));
            }

            canvas.Children.Add(new Polyline { Points = points, Stroke = colour, StrokeThickness = 2 });
            foreach (var point in layout.Lines[i].Dotted ? layout.Lines[i].Points : [])
            {
                Place(canvas, new Ellipse { Width = 8, Height = 8, Fill = colour }, AxisRoom + point.X - 4, point.Y - 4);
            }
        }
    }

    protected override int? Nearest(Windows.Foundation.Point inPlot) => Charts.NearestDay(_chart.Series, inPlot.X, PlotWidth);

    protected override ChartReading Read(int place)
    {
        var day = Charts.Read(_chart.Series, place, PlotWidth, Tall, _chart.Rupees);
        var marks = new List<(Windows.Foundation.Point, Brush)>();
        foreach (var (series, height) in day.Marks)
        {
            marks.Add((new Windows.Foundation.Point(day.X, height), _palette[series % _palette.Length]));
        }

        return new ChartReading(new Windows.Foundation.Point(day.X, Tall / 2), day.Text, marks, Rule: true);
    }
}

internal sealed partial class ScatterChartView : ChartView
{
    private readonly ScatterChart _chart;
    private readonly Brush _rising;
    private readonly Brush _falling;

    public ScatterChartView(ScatterChart chart, Brush rising, Brush falling)
        : base("Volatility against one-year return", "Scatter", "ScatterReadOut")
    {
        _chart = chart;
        _rising = rising;
        _falling = falling;
    }

    protected override int Count => _chart.Assets.Count;

    protected override void Draw(Canvas canvas)
    {
        var layout = Charts.Scatter(_chart.Assets, PlotWidth, Tall);
        Axes(canvas, layout.Y, layout.X, PlotWidth);
        var numbers = Charts.Numbers(layout.Dots, PlotWidth, Tall);
        for (var i = 0; i < layout.Dots.Count; i++)
        {
            var dot = layout.Dots[i];
            var size = dot.Radius * 2;
            Shape mark = dot.Rising
                ? new Ellipse { Width = size, Height = size, Fill = _rising }
                : new Polygon
                {
                    Points =
                    {
                        new Windows.Foundation.Point(dot.Radius, 0), new Windows.Foundation.Point(size, dot.Radius),
                        new Windows.Foundation.Point(dot.Radius, size), new Windows.Foundation.Point(0, dot.Radius),
                    },
                    Fill = _falling,
                };
            mark.Opacity = 0.85;
            Place(canvas, mark, AxisRoom + dot.X - dot.Radius, dot.Y - dot.Radius);
            var number = Ui.Muted((i + 1).ToString(System.Globalization.CultureInfo.InvariantCulture));
            number.FontSize = 11;
            number.Width = 16;
            number.TextAlignment = TextAlignment.Center;
            Place(canvas, number, AxisRoom + numbers[i].X, numbers[i].Y);
        }
    }

    protected override int? Nearest(Windows.Foundation.Point inPlot) =>
        Charts.NearestDot(Charts.Scatter(_chart.Assets, PlotWidth, Tall).Dots, inPlot.X, inPlot.Y);

    protected override ChartReading Read(int place)
    {
        // Left to right, so that the arrow keys go the way they point.
        var dot = Charts.Scatter(_chart.Assets, PlotWidth, Tall).Dots.OrderBy(d => d.X).ElementAt(place);
        var at = new Windows.Foundation.Point(dot.X, dot.Y);
        return new ChartReading(at, dot.Label, [], Rule: false, Ring: dot.Radius);
    }
}

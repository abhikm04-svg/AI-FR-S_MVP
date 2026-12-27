using AIFRS.Core;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;

namespace AIFRS;

/// <summary>Draws what <see cref="Results.Build"/> says is on the screen.</summary>
internal static class BlockView
{
    private const double ChartWidth = 900;
    private const double ChartHeight = 300;
    private const double AxisRoom = 56;

    private static readonly SolidColorBrush[] Palette =
    [
        Ui.Brush(255, 0x6C, 0xB6, 0xFF), Ui.Brush(255, 0xF2, 0xA9, 0x3B), Ui.Brush(255, 0x6F, 0xD3, 0x8B),
        Ui.Brush(255, 0xD9, 0x8C, 0xE8), Ui.Brush(255, 0xFF, 0x7B, 0x7B), Ui.Brush(255, 0x7F, 0xD8, 0xD8),
        Ui.Brush(255, 0xE6, 0xD3, 0x5A), Ui.Brush(255, 0xB0, 0xB8, 0xC4),
    ];

    private static readonly SolidColorBrush Grid_ = Ui.Brush(0x40, 0x80, 0x80, 0x80);

    public static UIElement Draw(AIFRS.Core.Block block) => block switch
    {
        Title t => Ui.Heading(t.Text, 28),
        Section s => Section(s),
        Subheading s => Ui.Heading(s.Text, 15),
        Note n => Ui.Text(n.Text),
        Warning w => new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Message = w.Text },
        Bullets b => Ui.Column(4, [.. b.Items.Select(i => Ui.Text("• " + i))]),
        Table t => Table(t),
        PriceSection p => Ui.Column(10, [.. p.Blocks.Select(Draw)]),
        Facts f => Table(new Table(new[] { "", "" }, f.Items.Select(i => (IReadOnlyList<string>)new[] { i.Label, i.Value }).ToArray()), header: false),
        Cards c => Cards(c),
        Allocation a => Allocation(a),
        LineChart c => Lines(c),
        ScatterChart c => Scatter(c),
        Report r => Ui.Card(Report(r.Lines)),
        _ => throw new ArgumentOutOfRangeException(nameof(block)),
    };

    private static UIElement Section(Section section)
    {
        var panel = Ui.Column(2, Ui.Heading(section.Text, 19));
        panel.Margin = new Thickness(0, 16, 0, 0);
        if (section.Subtitle is not null)
        {
            panel.Children.Add(Ui.Muted(section.Subtitle));
        }

        return panel;
    }

    private static UIElement Report(IReadOnlyList<MarkdownLine> lines)
    {
        var panel = Ui.Column(6);
        foreach (var line in lines)
        {
            if (line.Kind == LineKind.Rule)
            {
                panel.Children.Add(new Rectangle { Height = 1, Fill = Grid_, Margin = new Thickness(0, 8, 0, 8) });
                continue;
            }

            var text = new TextBlock { TextWrapping = TextWrapping.Wrap };
            if (line.Kind == LineKind.Bullet)
            {
                text.Inlines.Add(new Run { Text = "• " });
                text.Margin = new Thickness(12, 0, 0, 0);
            }
            else if (line.Kind == LineKind.Quote)
            {
                text.Margin = new Thickness(12, 0, 0, 0);
                text.Opacity = 0.8;
            }
            else if (line.Kind == LineKind.Heading)
            {
                text.FontSize = 17;
                text.Margin = new Thickness(0, 10, 0, 0);
            }

            foreach (var span in line.Spans)
            {
                text.Inlines.Add(new Run
                {
                    Text = span.Text,
                    FontWeight = span.Bold || line.Kind == LineKind.Heading ? FontWeights.SemiBold : FontWeights.Normal,
                });
            }

            panel.Children.Add(text);
        }

        return panel;
    }

    private static UIElement Table(Table table, bool header = true)
    {
        var grid = new Grid { ColumnSpacing = 20, RowSpacing = 6 };
        for (var column = 0; column < table.Headers.Count; column++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        }

        var rows = header ? table.Rows.Prepend(table.Headers).ToList() : [.. table.Rows];
        for (var row = 0; row < rows.Count; row++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            for (var column = 0; column < rows[row].Count; column++)
            {
                var cell = new TextBlock { Text = rows[row][column], MaxWidth = 360, TextWrapping = TextWrapping.Wrap };
                if (header && row == 0)
                {
                    cell.FontWeight = FontWeights.SemiBold;
                    if (table.Help?.GetValueOrDefault(rows[row][column]) is { } help)
                    {
                        cell.TextDecorations = Windows.UI.Text.TextDecorations.Underline;
                        ToolTipService.SetToolTip(cell, help);
                        AutomationProperties.SetHelpText(cell, help);
                    }
                }

                Grid.SetRow(cell, row);
                Grid.SetColumn(cell, column);
                grid.Children.Add(cell);
            }
        }

        return new ScrollViewer
        {
            Content = grid,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollMode = ScrollMode.Auto,
            VerticalScrollMode = ScrollMode.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Padding = new Thickness(0, 0, 0, 12),
        };
    }

    private static UIElement Cards(Cards cards)
    {
        var grid = new Grid { ColumnSpacing = 8, RowSpacing = 8 };
        const int across = 3;
        for (var column = 0; column < across; column++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition());
        }

        for (var i = 0; i < cards.Items.Count; i++)
        {
            if (i % across == 0)
            {
                grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            }

            var (title, big, small) = cards.Items[i];
            var card = Ui.Card(Ui.Column(2, Ui.Muted(title), Ui.Heading(big, 22), Ui.Muted(small)));
            Grid.SetRow(card, i / across);
            Grid.SetColumn(card, i % across);
            grid.Children.Add(card);
        }

        return grid;
    }

    private static UIElement Allocation(Allocation allocation)
    {
        var bar = new Grid { Height = 14 };
        var legend = Ui.Row(16);
        for (var i = 0; i < allocation.Parts.Count; i++)
        {
            var (name, percent) = allocation.Parts[i];
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(percent, GridUnitType.Star) });
            var part = new Rectangle { Fill = Palette[i % Palette.Length] };
            Grid.SetColumn(part, i);
            bar.Children.Add(part);
            legend.Children.Add(Legend(Palette[i % Palette.Length], $"{name} {Format.Pct(percent, 0)}"));
        }

        return Ui.Column(8, bar, legend);
    }

    private static UIElement Legend(Brush colour, string text) =>
        Ui.Row(6, new Rectangle { Width = 10, Height = 10, Fill = colour, VerticalAlignment = VerticalAlignment.Center }, Ui.Text(text));

    private static Canvas Axes(IReadOnlyList<Tick> y, IReadOnlyList<Tick> x)
    {
        var canvas = new Canvas { Width = ChartWidth + AxisRoom * 2, Height = ChartHeight + 32 };
        foreach (var tick in y)
        {
            canvas.Children.Add(new Microsoft.UI.Xaml.Shapes.Line
            {
                X1 = AxisRoom, X2 = AxisRoom + ChartWidth, Y1 = tick.Position, Y2 = tick.Position, Stroke = Grid_, StrokeThickness = 1,
            });
            Place(canvas, Ui.Muted(tick.Label), 4, tick.Position - 8);
        }

        foreach (var tick in x)
        {
            Place(canvas, Ui.Muted(tick.Label), AxisRoom + tick.Position - 30, ChartHeight + 10);
        }

        return canvas;
    }

    private static void Place(Canvas canvas, UIElement element, double left, double top)
    {
        Canvas.SetLeft(element, left);
        Canvas.SetTop(element, top);
        canvas.Children.Add(element);
    }

    /// <summary>The chart shrinks with the window and keeps its shape.</summary>
    private static Viewbox Fit(Canvas canvas, string description)
    {
        var box = new Viewbox { Child = canvas, Stretch = Stretch.Uniform, MaxWidth = canvas.Width };
        AutomationProperties.SetName(box, description);
        return box;
    }

    private static UIElement Lines(LineChart chart)
    {
        var layout = Charts.Lines(chart.Series, ChartWidth, ChartHeight, chart.Dotted);
        var canvas = Axes(layout.Y, layout.X);
        var legend = Ui.Row(16);
        for (var i = 0; i < layout.Lines.Count; i++)
        {
            var colour = Palette[i % Palette.Length];
            var points = new PointCollection();
            foreach (var point in layout.Lines[i].Points)
            {
                points.Add(new Windows.Foundation.Point(AxisRoom + point.X, point.Y));
            }

            canvas.Children.Add(new Polyline { Points = points, Stroke = colour, StrokeThickness = 2 });
            foreach (var point in layout.Lines[i].Dotted ? layout.Lines[i].Points : [])
            {
                var dot = new Ellipse { Width = 8, Height = 8, Fill = colour };
                Canvas.SetLeft(dot, AxisRoom + point.X - 4);
                Canvas.SetTop(dot, point.Y - 4);
                canvas.Children.Add(dot);
            }
            legend.Children.Add(Legend(colour, layout.Lines[i].Name));
        }

        var readOut = Ui.Muted("Point at the chart to read its values.").Id("ChartReadOut");
        // A background, so the pointer is seen between the lines too.
        canvas.Background = Ui.Brush(0, 0, 0, 0);
        canvas.PointerMoved += (_, args) => readOut.Text =
            Charts.ReadOut(chart.Series, args.GetCurrentPoint(canvas).Position.X - AxisRoom, ChartWidth);
        return Ui.Column(8, Fit(canvas, chart.Description), readOut, new ScrollViewer
        {
            Content = legend,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollMode = ScrollMode.Auto,
            VerticalScrollMode = ScrollMode.Disabled,
        });
    }

    private static UIElement Scatter(ScatterChart chart)
    {
        var layout = Charts.Scatter(chart.Assets, ChartWidth, ChartHeight);
        var canvas = Axes(layout.Y, layout.X);
        foreach (var dot in layout.Dots)
        {
            var circle = new Ellipse
            {
                Width = dot.Radius * 2,
                Height = dot.Radius * 2,
                Fill = dot.Rising ? Palette[2] : Palette[4],
                Opacity = 0.75,
            };
            ToolTipService.SetToolTip(circle, dot.Label);
            Place(canvas, circle, AxisRoom + dot.X - dot.Radius, dot.Y - dot.Radius);
        }

        var legend = Ui.Row(16, Legend(Palette[2], "Bullish trend"), Legend(Palette[4], "Bearish trend"), Ui.Muted("Larger dot: higher Sharpe ratio"));
        return Ui.Column(8, Fit(canvas, "Volatility against one-year return"), legend);
    }
}

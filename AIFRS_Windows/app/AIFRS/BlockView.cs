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
    private const double CardWidth = 240;

    private static SolidColorBrush[] Palette => Theme.Series;

    public static UIElement Draw(AIFRS.Core.Block block) => block switch
    {
        Title t => Ui.Heading(t.Text, 28),
        Section s => Section(s),
        Subheading s => Ui.Heading(s.Text, 15),
        Note n => Ui.Text(n.Text),
        Warning w => new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Message = w.Text },
        Bullets b => Ui.Column(4, [.. b.Items.Select(i => Ui.Text(AIFRS.Core.Markdown.Numbered(i) ? i : "• " + i))]),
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
                panel.Children.Add(new Rectangle { Height = 1, Fill = Theme.Line, Margin = new Thickness(0, 8, 0, 8) });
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
                text.Foreground = Theme.Muted;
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
        var grid = new Grid();
        for (var column = 0; column < table.Headers.Count; column++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        }

        var rows = header ? table.Rows.Prepend(table.Headers).ToList() : [.. table.Rows];
        var figures = Enumerable.Range(0, table.Headers.Count).Select(c => c > 0 && Look.Figures(table.Rows, c)).ToList();
        var names = new List<TranslateTransform>();
        for (var row = 0; row < rows.Count; row++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            for (var column = 0; column < rows[row].Count; column++)
            {
                var cell = new TextBlock { Text = rows[row][column], MaxWidth = 360, TextWrapping = TextWrapping.Wrap };
                if (figures[column])
                {
                    cell.HorizontalAlignment = HorizontalAlignment.Right;
                }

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
                else if (Look.ToneOf(cell.Text) is var tone && tone != Tone.Plain)
                {
                    cell.Foreground = Theme.Of(tone);
                }

                // A line under each row, to follow it across.
                var placed = new Border
                {
                    Child = cell,
                    Padding = new Thickness(column == 0 ? 0 : 12, 5, 12, 5),
                    BorderBrush = Theme.Line,
                    BorderThickness = new Thickness(0, 0, 0, 1),
                };
                if (column == 0)
                {
                    // The names stay where they are while the rest scrolls under them.
                    var stays = new TranslateTransform();
                    names.Add(stays);
                    placed.Background = Theme.Page;
                    placed.RenderTransform = stays;
                    Canvas.SetZIndex(placed, 1);
                }

                Grid.SetRow(placed, row);
                Grid.SetColumn(placed, column);
                grid.Children.Add(placed);
            }
        }

        var sideways = new ScrollViewer
        {
            Content = grid,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollMode = ScrollMode.Auto,
            VerticalScrollMode = ScrollMode.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Padding = new Thickness(0, 0, 0, 12),
        };
        sideways.ViewChanging += (_, args) => names.ForEach(n => n.X = args.NextView.HorizontalOffset);
        return sideways;
    }

    /// <summary>As many cards across as the width holds.</summary>
    private static UIElement Cards(Cards cards)
    {
        var grid = new Grid { ColumnSpacing = 8, RowSpacing = 8 };
        var made = new List<FrameworkElement>();
        foreach (var (title, big, small) in cards.Items)
        {
            var figure = Ui.Heading(big, 22);
            if (Look.ToneOf(big) is var tone && tone != Tone.Plain)
            {
                figure.Foreground = Theme.Of(tone);
            }

            var card = Ui.Card(Ui.Column(2, Ui.Muted(title), figure, Ui.Muted(small)));
            made.Add(card);
            grid.Children.Add(card);
        }

        void Lay(int across)
        {
            if (grid.ColumnDefinitions.Count == across)
            {
                return;
            }

            grid.ColumnDefinitions.Clear();
            grid.RowDefinitions.Clear();
            for (var column = 0; column < across; column++)
            {
                grid.ColumnDefinitions.Add(new ColumnDefinition());
            }

            for (var i = 0; i < made.Count; i++)
            {
                if (i % across == 0)
                {
                    grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                }

                Grid.SetRow(made[i], i / across);
                Grid.SetColumn(made[i], i % across);
            }
        }

        Lay(1);
        grid.SizeChanged += (_, args) => Lay(Math.Clamp((int)(args.NewSize.Width / CardWidth), 1, Math.Max(1, made.Count)));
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

    private static UIElement Lines(LineChart chart)
    {
        var legend = Ui.Row(16);
        var named = chart.Series.Where(s => s.Points.Count > 0).ToList();
        for (var i = 0; i < named.Count; i++)
        {
            legend.Children.Add(Legend(Palette[i % Palette.Length], named[i].Name));
        }

        return Ui.Column(8, new LineChartView(chart, Palette), legend);
    }

    private static UIElement Scatter(ScatterChart chart)
    {
        // A circle or a diamond, and a number: neither needs the colour to be told apart.
        var legend = Ui.Row(
            16,
            Legend(Palette[2], "● Bullish trend"),
            Legend(Palette[4], "◆ Bearish trend"),
            Ui.Muted("Larger mark: higher Sharpe ratio"));
        var key = Ui.Column(
            4,
            [.. chart.Assets.Select((a, i) => Ui.Text(
                $"{i + 1}. {(a.Trend == "Bullish" ? "●" : "◆")} {a.Name} · {Format.AssetClass(a.AssetClass)}"))]);
        // Beside the chart where there is room, so a number can be looked up without scrolling.
        var drawing = Ui.Column(8, new ScatterChartView(chart, Palette[2], Palette[4]), legend);
        var whole = new Grid { ColumnSpacing = 24, RowSpacing = 8 };
        whole.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        whole.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        whole.ColumnDefinitions.Add(new ColumnDefinition());
        whole.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(0) });
        whole.Children.Add(drawing);
        whole.Children.Add(key);
        Grid.SetRow(key, 1);
        whole.SizeChanged += (_, args) =>
        {
            var wide = args.NewSize.Width >= 800;
            whole.ColumnSpacing = wide ? 24 : 0;
            whole.ColumnDefinitions[1].Width = new GridLength(wide ? 280 : 0);
            Grid.SetRow(key, wide ? 0 : 1);
            Grid.SetColumn(key, wide ? 1 : 0);
        };
        return whole;
    }
}

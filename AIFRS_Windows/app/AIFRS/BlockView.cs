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
        Note n => Ui.Text(n.Text).Prose(),
        Warning w => new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Message = w.Text },
        Bullets b => Ui.Column(4, [.. b.Items.Select(i => Ui.Text(AIFRS.Core.Markdown.Numbered(i) ? i : "• " + i).Prose())]),
        Fold f => new Expander
        {
            Header = f.Title,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = Ui.Column(4, [.. f.Items.Select(i => Ui.Text("• " + i).Prose())]),
        }.Id("Fold"),
        Table t => Table(t),
        PriceSection p => Ui.Column(10, [.. p.Blocks.Select(Draw)]),
        Facts f => Table(new Table(new[] { "", "" }, f.Items.Select(i => (IReadOnlyList<string>)new[] { i.Label, i.Value }).ToArray()), header: false),
        Cards c => Cards(c),
        Allocation a => Allocation(a),
        SuggestedTable t => Suggested(t),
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
            panel.Children.Add(Ui.Muted(section.Subtitle).Prose());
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

            var text = new TextBlock { TextWrapping = TextWrapping.Wrap }.Prose();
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
        return header && table.Headers.Count > 3 ? Fitted(table, grid, sideways) : sideways;
    }

    /// <summary>The table as columns where they fit, and otherwise row by row with every column named
    /// under the row's name, so that nothing is out of sight.</summary>
    private static Grid Fitted(Table table, Grid columns, ScrollViewer wide)
    {
        var stacked = Stacked(table);
        stacked.Visibility = Visibility.Collapsed;
        var both = new Grid();
        both.Children.Add(wide);
        both.Children.Add(stacked);
        var needed = 0d;
        void Choose()
        {
            if (needed > 0 && both.ActualWidth > 0)
            {
                var narrow = needed > both.ActualWidth + 1;
                wide.Visibility = narrow ? Visibility.Collapsed : Visibility.Visible;
                stacked.Visibility = narrow ? Visibility.Visible : Visibility.Collapsed;
            }
        }

        columns.SizeChanged += (_, args) =>
        {
            needed = Math.Max(needed, args.NewSize.Width);
            Choose();
        };
        both.SizeChanged += (_, _) => Choose();
        return both;
    }

    private static StackPanel Stacked(Table table)
    {
        var rows = Ui.Column(0);
        foreach (var row in table.Rows)
        {
            var name = Ui.Text(row[0]);
            name.FontWeight = FontWeights.SemiBold;
            var rest = Ui.Row(16);
            for (var column = 1; column < row.Count; column++)
            {
                var cell = Ui.Text($"{table.Headers[column]}: {row[column]}");
                if (Look.ToneOf(row[column]) is var tone && tone != Tone.Plain)
                {
                    cell.Foreground = Theme.Of(tone);
                }

                if (table.Help?.GetValueOrDefault(table.Headers[column]) is { } help)
                {
                    ToolTipService.SetToolTip(cell, help);
                    AutomationProperties.SetHelpText(cell, help);
                }

                rest.Children.Add(cell);
            }

            rows.Children.Add(new Border
            {
                Child = Ui.Column(4, name, rest),
                Padding = new Thickness(0, 8, 0, 8),
                BorderBrush = Theme.Line,
                BorderThickness = new Thickness(0, 0, 0, 1),
            });
        }

        return rows;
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

            // An icon and a coloured edge to find a card by; its title says what it is.
            var accent = (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"];
            var icon = new FontIcon { Glyph = title.StartsWith("Chance", StringComparison.Ordinal) ? "\uE7C1" : "\uE9D2", FontSize = 14, Foreground = accent };
            var card = Ui.Card(Ui.Column(2, Ui.Row(8, icon, Ui.Muted(title)), figure, Ui.Muted(small)));
            card.BorderThickness = new Thickness(4, 1, 1, 1);
            card.BorderBrush = accent;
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
            var part = new Rectangle { Fill = Theme.OfClass(name) };
            Grid.SetColumn(part, i);
            bar.Children.Add(part);
            legend.Children.Add(Legend(Theme.OfClass(name), $"{name} {Format.Pct(percent, 0)}"));
        }

        return Ui.Column(8, bar, legend);
    }

    /// <summary>A card for each class: a holding's name and kind at the left, its share large at
    /// the right with the money under it. Names wrap, so nothing is cut off in a small window.</summary>
    private static UIElement Suggested(SuggestedTable table)
    {
        var money = table.Amount is not null || table.Monthly is not null
            || table.Classes.Any(c => c.Amount is not null || c.Monthly is not null);
        var cards = new List<FrameworkElement>();
        foreach (var group in table.Classes)
        {
            var colour = Theme.OfClass(group.Name);
            var head = Line(
                Ui.Row(8, new Rectangle { Width = 12, Height = 12, RadiusX = 3, RadiusY = 3, Fill = colour, VerticalAlignment = VerticalAlignment.Center }, Ui.Heading(group.Name, 16)),
                Ui.Heading(Format.Pct(group.Percent), 16),
                money ? Money(group.Amount, group.Monthly) : null);
            var rows = Ui.Column(0, head);
            foreach (var holding in group.Holdings)
            {
                var share = new TextBlock { Text = Format.Pct(holding.Percent), FontSize = 20, FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Right };
                // How big the share is, drawn: the figure beside it says the same.
                var track = new Grid { Width = 96, Height = 4, HorizontalAlignment = HorizontalAlignment.Right };
                track.Children.Add(new Rectangle { Fill = Theme.Line, RadiusX = 2, RadiusY = 2 });
                track.Children.Add(new Rectangle { Fill = colour, RadiusX = 2, RadiusY = 2, Width = 96 * Math.Clamp(holding.Percent, 0, 100) / 100, HorizontalAlignment = HorizontalAlignment.Left });
                var row = Line(Ui.Column(2, Ui.Text(holding.Name), Ui.Muted(holding.Detail)), Ui.Column(2, share, track), money ? Money(holding.Amount, holding.Monthly) : null);
                rows.Children.Add(new Border { Child = row, BorderBrush = Theme.Line, BorderThickness = new Thickness(0, 1, 0, 0), Padding = new Thickness(0, 8, 0, 8) });
            }

            var card = Ui.Card(rows);
            card.BorderThickness = new Thickness(4, 1, 1, 1);
            card.BorderBrush = colour;
            cards.Add(card);
        }

        // The largest class beside the others where the window is wide, one under another where not.
        var all = Ui.Column(8);
        all.Id("SuggestedPortfolio");
        if (cards.Count > 1)
        {
            all.Children.Add(Ui.TwoUp(cards[0], Ui.Column(8, [.. cards.Skip(1)]), needs: 1200));
        }
        else
        {
            cards.ForEach(all.Children.Add);
        }

        if (table.Amount is not null || table.Monthly is not null)
        {
            var total = Ui.Card(Line(Ui.Heading("Total", 16), new TextBlock(), Money(table.Amount, table.Monthly)));
            all.Children.Add(total);
        }

        return all;
    }

    private static FrameworkElement Money(string? amount, string? monthly)
    {
        var column = Ui.Column(2);
        foreach (var text in new[] { amount, monthly is null ? null : monthly + " a month" })
        {
            if (text is not null)
            {
                column.Children.Add(new TextBlock { Text = text, HorizontalAlignment = HorizontalAlignment.Right });
            }
        }

        return column;
    }

    /// <summary>A name that takes what room there is, then a share and money in columns that line up.</summary>
    private static Grid Line(FrameworkElement name, FrameworkElement share, FrameworkElement? money)
    {
        var grid = new Grid { ColumnSpacing = 16 };
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(112) });
        share.HorizontalAlignment = HorizontalAlignment.Right;
        share.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(share, 1);
        grid.Children.Add(name);
        grid.Children.Add(share);
        // With no amounts there is no column for them, and the share stands at the right edge.
        if (money is not null)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(128) });
            money.HorizontalAlignment = HorizontalAlignment.Right;
            money.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(money, 2);
            grid.Children.Add(money);
        }
        return grid;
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
            Legend(Palette[3], "◆ Bearish trend"),
            Ui.Muted("Larger mark: higher Sharpe ratio"));
        var key = Ui.Column(
            4,
            [.. chart.Assets.Select((a, i) => Ui.Text(
                $"{i + 1}. {(a.Trend == "Bullish" ? "●" : "◆")} {a.Name} · {Format.AssetClass(a.AssetClass)}"))]);
        // Beside the chart where there is room, so a number can be looked up without scrolling.
        var drawing = Ui.Column(8, new ScatterChartView(chart, Palette[2], Palette[3]), legend);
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

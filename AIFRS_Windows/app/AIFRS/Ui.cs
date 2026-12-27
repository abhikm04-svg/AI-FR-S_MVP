using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace AIFRS;

/// <summary>The window is built in code; these keep that short.</summary>
internal static class Ui
{
    public static T Id<T>(this T element, string automationId)
        where T : FrameworkElement
    {
        AutomationProperties.SetAutomationId(element, automationId);
        return element;
    }

    public static StackPanel Column(double spacing, params UIElement[] children)
    {
        var panel = new StackPanel { Spacing = spacing };
        foreach (var child in children)
        {
            panel.Children.Add(child);
        }

        return panel;
    }

    internal static WrapRow Row(double spacing, params UIElement[] children)
    {
        var panel = new WrapRow { Spacing = spacing };
        foreach (var child in children)
        {
            panel.Children.Add(child);
        }

        return panel;
    }

    public static TextBlock Text(string text) => new() { Text = text, TextWrapping = TextWrapping.Wrap };

    public static TextBlock Heading(string text, double size = 24)
    {
        var block = Text(text);
        block.FontSize = size;
        block.FontWeight = FontWeights.SemiBold;
        AutomationProperties.SetHeadingLevel(
            block, size > 20 ? Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level1
                : Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level2);
        return block;
    }

    public static TextBlock Muted(string text)
    {
        var block = Text(text);
        block.Foreground = Theme.Muted;
        block.FontSize = 12;
        return block;
    }

    public static Button Button(string label, string automationId, Action click, bool accent = false)
    {
        var button = new Button { Content = label }.Id(automationId);
        if (accent)
        {
            button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        }

        button.Click += (_, _) => click();
        return button;
    }

    /// <summary>What a screen with nothing on it yet shows: an icon, a sentence and, where there is a
    /// way to begin from here, its button.</summary>
    public static Border Empty(string glyph, TextBlock sentence, Button? start = null)
    {
        sentence.HorizontalAlignment = HorizontalAlignment.Center;
        sentence.TextAlignment = TextAlignment.Center;
        var column = Column(12, new FontIcon { Glyph = glyph, FontSize = 40, Foreground = Theme.Muted }, sentence);
        if (start is not null)
        {
            start.HorizontalAlignment = HorizontalAlignment.Center;
            column.Children.Add(start);
        }

        return Card(column);
    }

    public static Border Card(UIElement content) => new()
    {
        Padding = new Thickness(16),
        CornerRadius = new CornerRadius(8),
        BorderThickness = new Thickness(1),
        BorderBrush = Theme.Line,
        Background = Theme.Card,
        Child = content,
    };

    /// <summary>A line of text is not read well much wider than this.</summary>
    private const double ReadingWidth = 1160;

    /// <summary>A page: one scrolling column as wide as the window gives it, up to a readable width.</summary>
    public static ScrollViewer Page(UIElement content)
    {
        var around = new Border { Padding = new Thickness(32, 24, 32, 32), Child = content };
        var page = new ScrollViewer { Background = Theme.Page, Content = around };
        // The room past the reading width is left at the right, so the page still starts by the menu.
        page.SizeChanged += (_, args) =>
            around.Padding = new Thickness(32, 24, Math.Max(32, args.NewSize.Width - ReadingWidth), 32);
        return page.Id("Page");
    }

    /// <summary>Two groups side by side where there is room for both, and one above the other where
    /// there is not.</summary>
    public static Grid TwoUp(FrameworkElement first, FrameworkElement second, double needs = 880)
    {
        var grid = new Grid { ColumnSpacing = 32, RowSpacing = 16 };
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(0) });
        grid.Children.Add(first);
        grid.Children.Add(second);
        Grid.SetRow(second, 1);
        grid.SizeChanged += (_, args) =>
        {
            var wide = args.NewSize.Width >= needs;
            grid.ColumnSpacing = wide ? 32 : 0;
            grid.ColumnDefinitions[1].Width = wide ? new GridLength(1, GridUnitType.Star) : new GridLength(0);
            Grid.SetRow(second, wide ? 0 : 1);
            Grid.SetColumn(second, wide ? 1 : 0);
        };
        return grid;
    }
}

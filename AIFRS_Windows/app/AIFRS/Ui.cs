using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace AIFRS;

/// <summary>The window is built in code; these keep that short.</summary>
internal static class Ui
{
    /// <summary>Behind every page, and behind what must hide what scrolls under it.</summary>
    public static SolidColorBrush PageColour { get; } = Brush(255, 0x14, 0x14, 0x14);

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
        block.Opacity = 0.75;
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

    public static Border Card(UIElement content) => new()
    {
        Padding = new Thickness(16),
        CornerRadius = new CornerRadius(8),
        BorderThickness = new Thickness(1),
        BorderBrush = Brush(0x40, 0x80, 0x80, 0x80),
        Background = Brush(0x14, 0x80, 0x80, 0x80),
        Child = content,
    };

    /// <summary>A page: one scrolling column as wide as the window gives it.</summary>
    public static ScrollViewer Page(UIElement content) => new ScrollViewer
    {
        Background = PageColour,
        Content = new Border { Padding = new Thickness(32, 24, 32, 32), Child = content },
    }.Id("Page");

    public static SolidColorBrush Brush(byte a, byte r, byte g, byte b) => new(Windows.UI.Color.FromArgb(a, r, g, b));
}

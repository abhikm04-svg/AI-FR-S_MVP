using AIFRS.Core;
using Microsoft.UI.Xaml.Media;

namespace AIFRS;

/// <summary>The brushes the screens are drawn with. Changing Windows between light and dark changes
/// their colours, and everything drawn with them follows.</summary>
internal static class Theme
{
    public static SolidColorBrush Page { get; } = new();

    public static SolidColorBrush Card { get; } = new();

    public static SolidColorBrush Line { get; } = new();

    public static SolidColorBrush Muted { get; } = new();

    public static SolidColorBrush Gain { get; } = new();

    public static SolidColorBrush Loss { get; } = new();

    public static SolidColorBrush Equity { get; } = new();

    public static SolidColorBrush Debt { get; } = new();

    public static SolidColorBrush Gold { get; } = new();

    /// <summary>The one colour of an asset class, the same wherever it is drawn.</summary>
    public static SolidColorBrush OfClass(string name) => name switch
    {
        "Equity" => Equity,
        "Debt" => Debt,
        "Gold" => Gold,
        _ => Muted,
    };

    public static SolidColorBrush[] Series { get; } =
        Enumerable.Range(0, 8).Select(_ => new SolidColorBrush()).ToArray();

    public static void Use(bool dark)
    {
        if (new Windows.UI.ViewManagement.AccessibilitySettings().HighContrast)
        {
            UseSystemColours();
            return;
        }

        var colours = dark ? Look.Dark : Look.Light;
        static Windows.UI.Color Of(int rgb) =>
            Windows.UI.Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
        Page.Color = Of(colours.Page);
        Card.Color = Of(colours.Card);
        Line.Color = Of(colours.Line);
        Muted.Color = Of(colours.Muted);
        Gain.Color = Of(colours.Gain);
        Loss.Color = Of(colours.Loss);
        Equity.Color = Of(colours.Equity);
        Debt.Color = Of(colours.Debt);
        Gold.Color = Of(colours.Gold);
        for (var i = 0; i < Series.Length; i++)
        {
            Series[i].Color = Of(colours.Series[i]);
        }
    }

    /// <summary>High contrast: the colours the person chose in Windows, and nothing else. Every mark
    /// is also named or shaped, so none is lost.</summary>
    private static void UseSystemColours()
    {
        static Windows.UI.Color System(string name) =>
            (Windows.UI.Color)Microsoft.UI.Xaml.Application.Current.Resources[$"SystemColor{name}Color"];
        Page.Color = Card.Color = System("Window");
        var text = System("WindowText");
        Line.Color = Muted.Color = Gain.Color = Loss.Color = text;
        Equity.Color = System("Highlight");
        Debt.Color = text;
        Gold.Color = System("Hotlight");
        for (var i = 0; i < Series.Length; i++)
        {
            Series[i].Color = (i % 3) switch { 0 => System("Highlight"), 1 => text, _ => System("Hotlight") };
        }
    }

    public static SolidColorBrush Of(Tone tone) => tone == Tone.Gain ? Gain : Loss;
}

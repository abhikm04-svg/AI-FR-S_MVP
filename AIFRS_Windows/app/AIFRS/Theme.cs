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

    public static IReadOnlyList<SolidColorBrush> Series { get; } =
        [.. Enumerable.Range(0, 8).Select(_ => new SolidColorBrush())];

    public static void Use(bool dark)
    {
        var colours = dark ? Look.Dark : Look.Light;
        static Windows.UI.Color Of(int rgb) =>
            Windows.UI.Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb);
        Page.Color = Of(colours.Page);
        Card.Color = Of(colours.Card);
        Line.Color = Of(colours.Line);
        Muted.Color = Of(colours.Muted);
        Gain.Color = Of(colours.Gain);
        Loss.Color = Of(colours.Loss);
        for (var i = 0; i < Series.Count; i++)
        {
            Series[i].Color = Of(colours.Series[i]);
        }
    }

    public static SolidColorBrush Of(Tone tone) => tone == Tone.Gain ? Gain : Loss;
}

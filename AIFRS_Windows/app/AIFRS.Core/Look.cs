using System.Text.RegularExpressions;

namespace AIFRS.Core;

/// <summary>A colour, as 0xRRGGBB.</summary>
public sealed record Colours(
    int Page, int Card, int Line, int Muted, int Gain, int Loss, IReadOnlyList<int> Series,
    int Equity, int Debt, int Gold);

public enum Tone
{
    Plain,
    Gain,
    Loss,
}

/// <summary>How the screens look, apart from the window that draws them: the two palettes, and what
/// deserves a colour or a side of its column.</summary>
public static partial class Look
{
    private static readonly Dictionary<string, string> Jumps = new()
    {
        [Results.PortfolioTitle] = "Portfolio",
        ["Will it reach your goal?"] = "Your goal",
        ["Backtest: portfolio and benchmark"] = "Backtest",
        ["Risk and return"] = "Risk and return",
        ["Interest and inflation rates"] = "Rates",
        ["Disclaimer"] = "Disclaimer",
    };

    /// <summary>The short link to a section of the results, for the few worth jumping to.</summary>
    public static string? Jump(string section) => Jumps.GetValueOrDefault(section);

    public static Colours Light { get; } = new(
        0xF5F5F5, 0xFFFFFF, 0xD8D7D2, 0x52514E, 0x0A6E47, 0xB3261E,
        [0x2A78D6, 0xC2521F, 0x12855C, 0xC4507C, 0x5B6270, 0x8C3B2A, 0xA0329F, 0x5E6B00],
        Equity: 0x5B4BC4, Debt: 0x0E7490, Gold: 0x8A6D00);

    public static Colours Dark { get; } = new(
        0x141414, 0x1F1F1F, 0x3A3A37, 0xC3C2B7, 0x4CC38A, 0xFF8A8A,
        [0x3987E5, 0xE06A38, 0x1FAE7C, 0xD9659A, 0x9AA3B2, 0xD07A66, 0xD77BD6, 0x9AAB2E],
        Equity: 0x9C8CFF, Debt: 0x35B6D4, Gold: 0xE0B52E);

    /// <summary>The WCAG contrast ratio of two colours, from 1 to 21.</summary>
    public static double Contrast(int first, int second)
    {
        static double Part(int value)
        {
            var c = value / 255.0;
            return c <= 0.04045 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4);
        }

        static double Luminance(int colour) =>
            (0.2126 * Part(colour >> 16 & 255)) + (0.7152 * Part(colour >> 8 & 255)) + (0.0722 * Part(colour & 255));

        var (a, b) = (Luminance(first), Luminance(second));
        return (Math.Max(a, b) + 0.05) / (Math.Min(a, b) + 0.05);
    }

    [GeneratedRegex(@"^[+\-]?(₹-?)?\d[\d,]*(\.\d+)?\s*(%|×)?$")]
    private static partial Regex Figure();

    /// <summary>A signed figure is a gain or a loss. The sign says so too: the colour only helps.</summary>
    public static Tone ToneOf(string text)
    {
        if (!Figure().IsMatch(text) || text.AsSpan().IndexOfAnyInRange('1', '9') < 0)
        {
            return Tone.Plain;
        }

        return text[0] switch
        {
            '+' => Tone.Gain,
            '-' => Tone.Loss,
            _ => text.StartsWith("₹-", StringComparison.Ordinal) ? Tone.Loss : Tone.Plain,
        };
    }

    /// <summary>Whether a table's column holds figures, which line up at the right.</summary>
    public static bool Figures(IReadOnlyList<IReadOnlyList<string>> rows, int column)
    {
        var cells = rows.Where(r => column < r.Count).Select(r => r[column])
            .Where(c => c.Length > 0 && c != Format.Missing && c != "-")
            .ToList();
        return cells.Count > 0 && cells.All(c => Figure().IsMatch(c));
    }
}

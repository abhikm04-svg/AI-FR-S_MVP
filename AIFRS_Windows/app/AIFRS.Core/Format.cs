using System.Globalization;

namespace AIFRS.Core;

/// <summary>Numbers as the web app shows them; a dash for what could not be computed.</summary>
public static class Format
{
    public const string Missing = "—";

    private static readonly CultureInfo Plain = CultureInfo.InvariantCulture;

    // Indian grouping (9,00,000), set here so it does not depend on the PC's language.
    private static readonly NumberFormatInfo Rupees = new() { NumberGroupSizes = [3, 2], NumberGroupSeparator = "," };

    public static string Num(double? value, int digits = 2)
    {
        if (value is not { } v || !double.IsFinite(v))
        {
            return Missing;
        }

        var text = v.ToString("F" + digits, Plain);
        // What rounds to nothing is nothing, not "-0.0".
        return text.AsSpan().IndexOfAnyInRange('1', '9') < 0 ? text.TrimStart('-') : text;
    }

    public static string Pct(double? value, int digits = 1) =>
        value is { } v && double.IsFinite(v) ? Num(v, digits) + "%" : Missing;

    public static string SignedPct(double? value, int digits = 1) =>
        value is > 0 ? "+" + Pct(value, digits) : Pct(value, digits);

    public static string Inr(double? value) =>
        value is { } v && double.IsFinite(v)
            ? "₹" + Math.Round(v, MidpointRounding.AwayFromZero).ToString("N0", Rupees)
            : Missing;

    /// <summary>A fraction (a probability, a capture ratio) as a whole percentage.</summary>
    public static string FractionPct(double? value)
    {
        if (value is not { } v || !double.IsFinite(v))
        {
            return Missing;
        }

        var whole = Math.Round(v * 100, MidpointRounding.AwayFromZero);
        // Something that can happen is never shown as never.
        return whole == 0 && v > 0 ? "less than 1%" : whole.ToString("F0", Plain) + "%";
    }

    public static string AssetClass(string value) => value switch
    {
        "equity" => "Equity",
        "debt" => "Debt",
        "gold" => "Gold",
        "cash" => "Not invested",
        _ => value,
    };

    public static string Years(double years) => $"{years.ToString("0.##", Plain)} {(years == 1 ? "year" : "years")}";

    /// <summary>A date as it is shown, whatever region Windows is set to.</summary>
    public static string Day(DateTime day) => day.ToString("d MMM yyyy", CultureInfo.InvariantCulture);

    /// <summary>A date the engine wrote as yyyy-MM-dd; anything else is left as it is.</summary>
    public static string Day(string date) =>
        DateTime.TryParseExact(date, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var day) ? Day(day) : date;

    /// <summary>A date and the time of day, shown the same way everywhere.</summary>
    public static string Moment(DateTime at) => Day(at) + ", " + at.ToString("HH:mm", CultureInfo.InvariantCulture);

    public static string Ago(DateTimeOffset then, DateTimeOffset now)
    {
        var minutes = (int)(now - then).TotalMinutes;
        return minutes switch
        {
            < 1 => "just now",
            < 60 => $"{minutes}m ago",
            < 24 * 60 => $"{minutes / 60}h ago",
            _ => $"{minutes / (24 * 60)}d ago",
        };
    }
}

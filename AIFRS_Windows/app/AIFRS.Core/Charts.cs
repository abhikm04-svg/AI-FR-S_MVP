using System.Globalization;

namespace AIFRS.Core;

public sealed record Point(double X, double Y);

public sealed record Tick(double Position, string Label);

public sealed record Line(string Name, IReadOnlyList<Point> Points, bool Dotted = false);

/// <summary>A line chart laid out in a box of the given size; (0, 0) is the top left.</summary>
public sealed record LineLayout(IReadOnlyList<Line> Lines, IReadOnlyList<Tick> Y, IReadOnlyList<Tick> X);

public sealed record Dot(double X, double Y, double Radius, string Label, bool Rising);

public sealed record ScatterLayout(IReadOnlyList<Dot> Dots, IReadOnlyList<Tick> Y, IReadOnlyList<Tick> X);

public static class Charts
{
    private const int YTicks = 4;
    private const int Dates = 5;

    public static LineLayout Lines(
        IReadOnlyList<(string Name, IReadOnlyList<PricePoint> Points)> series, double width, double height,
        string? dotted = null)
    {
        var all = series.SelectMany(s => s.Points).ToList();
        if (all.Count == 0)
        {
            return new([], [], []);
        }

        var days = all.Select(p => Day(p.Date)).ToList();
        var (from, to) = (days.Min(), days.Max());
        var (low, high) = Range(all.Select(p => p.Value));
        double X(string date) => to == from ? width / 2 : (Day(date) - from) / (double)(to - from) * width;
        double Y(double value) => height - (value - low) / (high - low) * height;

        var lines = series
            .Where(s => s.Points.Count > 0)
            .Select(s => new Line(s.Name, [.. s.Points.Select(p => new Point(X(p.Date), Y(p.Value)))], s.Name == dotted))
            .ToList();
        var dates = Enumerable.Range(0, Dates)
            .Select(i => from + (to - from) * i / (Dates - 1))
            .Distinct()
            .Select(d => DateOnly.FromDayNumber(d).ToString("yyyy-MM-dd", CultureInfo.InvariantCulture))
            .Select(d => new Tick(X(d), d));
        return new(
            lines,
            Ticks(low, high, v => Y(v), v => v.ToString("0", CultureInfo.InvariantCulture)),
            [.. dates]);
    }

    /// <summary>The date under a pointer at <paramref name="x"/> and every series' value then.</summary>
    public static string ReadOut(
        IReadOnlyList<(string Name, IReadOnlyList<PricePoint> Points)> series, double x, double width)
    {
        var days = series.SelectMany(s => s.Points).Select(p => Day(p.Date)).Distinct().ToList();
        if (days.Count == 0)
        {
            return "";
        }

        var (from, to) = (days.Min(), days.Max());
        var at = from + Math.Clamp(x / width, 0, 1) * (to - from);
        var day = days.MinBy(d => Math.Abs(d - at));
        var date = DateOnly.FromDayNumber(day).ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
        var values = series
            .SelectMany(s => s.Points.Where(p => p.Date == date).Take(1).Select(p => $"{s.Name}: {Format.Num(p.Value)}"));
        return string.Join(" · ", values.Prepend(date));
    }

    /// <summary>Volatility across, one-year return up, a larger dot for a higher Sharpe ratio.</summary>
    public static ScatterLayout Scatter(IReadOnlyList<AssetMetrics> assets, double width, double height)
    {
        if (assets.Count == 0)
        {
            return new([], [], []);
        }

        var (xLow, xHigh) = Range(assets.Select(a => a.VolatilityPct).Append(0));
        var (yLow, yHigh) = Range(assets.Select(a => a.Return1yPct));
        double X(double v) => (v - xLow) / (xHigh - xLow) * width;
        double Y(double v) => height - (v - yLow) / (yHigh - yLow) * height;
        var dots = assets.Select(a => new Dot(
            X(a.VolatilityPct), Y(a.Return1yPct), 4 + Math.Clamp(a.SharpeRatio, 0, 3) * 2,
            $"{a.Name}: {Format.SignedPct(a.Return1yPct)} with {Format.Pct(a.VolatilityPct)} volatility\n"
            + $"Sharpe {Format.Num(a.SharpeRatio)} · P/E {a.PeRatio} · ROE {a.Roe}",
            a.Trend == "Bullish")).ToList();
        static string Label(double v) => v.ToString("0", CultureInfo.InvariantCulture) + "%";
        return new(dots, Ticks(yLow, yHigh, Y, Label), Ticks(xLow, xHigh, X, Label));
    }

    private static int Day(string date) => DateOnly.ParseExact(date, "yyyy-MM-dd", CultureInfo.InvariantCulture).DayNumber;

    private static (double Low, double High) Range(IEnumerable<double> values)
    {
        var list = values.ToList();
        var (low, high) = (list.Min(), list.Max());
        var pad = high == low ? 1 : (high - low) * 0.05;
        return (low - pad, high + pad);
    }

    private static List<Tick> Ticks(double low, double high, Func<double, double> at, Func<double, string> label) =>
        [.. Enumerable.Range(0, YTicks + 1)
            .Select(i => low + (high - low) * i / YTicks)
            .Select(v => new Tick(at(v), label(v)))];
}

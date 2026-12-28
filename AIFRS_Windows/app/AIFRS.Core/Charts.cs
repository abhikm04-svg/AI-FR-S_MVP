using System.Globalization;

namespace AIFRS.Core;

public sealed record Point(double X, double Y);

public sealed record Tick(double Position, string Label);

public sealed record Line(string Name, IReadOnlyList<Point> Points, bool Dotted = false);

/// <summary>A line chart laid out in a box of the given size; (0, 0) is the top left.</summary>
public sealed record LineLayout(IReadOnlyList<Line> Lines, IReadOnlyList<Tick> Y, IReadOnlyList<Tick> X);

public sealed record Dot(double X, double Y, double Radius, string Label, bool Rising);

public sealed record ScatterLayout(IReadOnlyList<Dot> Dots, IReadOnlyList<Tick> Y, IReadOnlyList<Tick> X);

/// <summary>One date of a line chart: where it is, each series' height there, and what to say.</summary>
public sealed record DayRead(double X, IReadOnlyList<(int Series, double Y)> Marks, string Text);

public static class Charts
{
    private const int YTicks = 4;
    private const int Dates = 5;

    public static LineLayout Lines(
        IReadOnlyList<(string Name, IReadOnlyList<PricePoint> Points)> series, double width, double height,
        string? dotted = null, bool rupees = false)
    {
        var all = series.SelectMany(s => s.Points).ToList();
        if (all.Count == 0)
        {
            return new([], [], []);
        }

        var days = all.Select(p => Day(p.Date)).ToList();
        var (from, to) = (days.Min(), days.Max());
        var (low, high) = LineRange(all.Select(p => p.Value));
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
            .Select(d => new Tick(X(d), Format.Day(d)));
        return new(
            lines,
            Ticks(low, high, v => Y(v), v => rupees ? Format.Inr(v) : v.ToString("0", CultureInfo.InvariantCulture)),
            [.. dates]);
    }

    /// <summary>Every date any series has, in order.</summary>
    public static IReadOnlyList<string> Days(IReadOnlyList<(string Name, IReadOnlyList<PricePoint> Points)> series) =>
        [.. series.SelectMany(s => s.Points).Select(p => p.Date).Distinct().Order(StringComparer.Ordinal)];

    /// <summary>Which of <see cref="Days"/> is nearest to <paramref name="x"/> in a plot of that width.</summary>
    public static int NearestDay(
        IReadOnlyList<(string Name, IReadOnlyList<PricePoint> Points)> series, double x, double width)
    {
        var days = Days(series).Select(Day).ToList();
        var at = days[0] + Math.Clamp(x / width, 0, 1) * (days[^1] - days[0]);
        return days.IndexOf(days.MinBy(d => Math.Abs(d - at)));
    }

    public static DayRead Read(
        IReadOnlyList<(string Name, IReadOnlyList<PricePoint> Points)> series, int place, double width, double height, bool rupees = false)
    {
        var days = Days(series);
        var date = days[place];
        var (from, to) = (Day(days[0]), Day(days[^1]));
        var (low, high) = LineRange(series.SelectMany(s => s.Points).Select(p => p.Value));
        var x = to == from ? width / 2 : (Day(date) - from) / (double)(to - from) * width;
        var marks = new List<(int, double)>();
        var lines = new List<string> { Format.Day(date) };
        var drawn = series.Where(s => s.Points.Count > 0).ToList();
        for (var i = 0; i < drawn.Count; i++)
        {
            if (drawn[i].Points.FirstOrDefault(p => p.Date == date) is { } point)
            {
                marks.Add((i, height - (point.Value - low) / (high - low) * height));
                lines.Add($"{drawn[i].Name}: {(rupees ? Format.Inr(point.Value) : Format.Num(point.Value))}");
            }
        }

        return new(x, marks, string.Join('\n', lines));
    }

    /// <summary>How far beyond a dot's edge a pointer still counts as on it.</summary>
    private const double Reach = 16;

    /// <summary>Which dot, counted from the left, a place is on or close to; none when it is not near any.</summary>
    public static int? NearestDot(IReadOnlyList<Dot> dots, double x, double y)
    {
        double Away(Dot d) => Math.Sqrt(Math.Pow(d.X - x, 2) + Math.Pow(d.Y - y, 2));
        var across = dots.OrderBy(d => d.X).ToList();
        var nearest = across.MinBy(d => Away(d) - d.Radius);
        return nearest is null || Away(nearest) > nearest.Radius + Reach ? null : across.IndexOf(nearest);
    }

    /// <summary>Where a box of the given size goes beside a place: right of it, or left when there is
    /// no room, and always inside the area.</summary>
    public static (double Left, double Top) TipPlace(
        double x, double y, double tipWidth, double tipHeight, double width, double height)
    {
        const double gap = 16;
        var left = x + gap + tipWidth <= width ? x + gap : x - gap - tipWidth;
        return (Math.Clamp(left, 0, Math.Max(0, width - tipWidth)),
            Math.Clamp(y - tipHeight / 2, 0, Math.Max(0, height - tipHeight)));
    }

    /// <summary>Volatility across, one-year return up, a larger dot for a higher Sharpe ratio.</summary>
    /// <summary>Where each dot's number goes, as the top left of a square of that size: beside its dot,
    /// and clear of the other numbers and dots where there is room.</summary>
    public static IReadOnlyList<Point> Numbers(IReadOnlyList<Dot> dots, double width, double height, double size = 16)
    {
        var placed = new List<Point>();
        foreach (var dot in dots)
        {
            var near = new List<Point>();
            for (var ring = 0; ring < 4; ring++)
            {
                var away = dot.Radius + 1 + (ring * size);
                near.Add(new(dot.X + away, dot.Y - (size / 2)));
                near.Add(new(dot.X - away - size, dot.Y - (size / 2)));
                near.Add(new(dot.X - (size / 2), dot.Y - away - size));
                near.Add(new(dot.X - (size / 2), dot.Y + away));
            }

            bool Free(Point at) =>
                at.X >= 0 && at.Y >= 0 && at.X + size <= width && at.Y + size <= height
                && placed.All(p => Math.Abs(p.X - at.X) >= size || Math.Abs(p.Y - at.Y) >= size)
                && dots.All(d => d.X + d.Radius <= at.X || d.X - d.Radius >= at.X + size
                    || d.Y + d.Radius <= at.Y || d.Y - d.Radius >= at.Y + size);

            var found = near.FindIndex(Free);
            placed.Add(found >= 0 ? near[found] : near[0]);
        }

        return placed;
    }

    public static ScatterLayout Scatter(IReadOnlyList<AssetMetrics> assets, double width, double height)
    {
        if (assets.Count == 0)
        {
            return new([], [], []);
        }

        var (xLow, xHigh) = Range(assets.Select(a => a.VolatilityPct).Append(0));
        // Volatility is never negative, so its axis starts at nothing.
        xLow = 0;
        var (yLow, yHigh) = Range(assets.Select(a => a.Return1yPct));
        double X(double v) => (v - xLow) / (xHigh - xLow) * width;
        double Y(double v) => height - (v - yLow) / (yHigh - yLow) * height;
        var dots = assets.Select(a => new Dot(
            X(a.VolatilityPct), Y(a.Return1yPct), 4 + (a.Sharpe1Y == "n/a" ? 0 : Math.Clamp(a.SharpeRatio, 0, 3) * 2),
            $"{a.Name}: {Format.SignedPct(a.Return1yPct)} with {Format.Pct(a.VolatilityPct)} volatility\n"
            + $"Sharpe {a.Sharpe1Y} (1Y) · P/E {a.PeRatio} · ROE {a.Roe}",
            a.Trend == "Bullish")).ToList();
        static string Label(double v) => v.ToString("0", CultureInfo.InvariantCulture) + "%";
        return new(dots, Ticks(yLow, yHigh, Y, Label), Ticks(xLow, xHigh, X, Label));
    }

    private static int Day(string date) => DateOnly.ParseExact(date, "yyyy-MM-dd", CultureInfo.InvariantCulture).DayNumber;

    /// <summary>As <see cref="Range"/>, but the margin below does not take the axis under zero
    /// when nothing drawn is under it: money and prices cannot be.</summary>
    private static (double Low, double High) LineRange(IEnumerable<double> values)
    {
        var list = values.ToList();
        var (low, high) = Range(list);
        return (list.Min() >= 0 ? Math.Max(0, low) : low, high);
    }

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

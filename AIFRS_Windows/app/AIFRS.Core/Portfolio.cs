using System.Globalization;
using System.Text.Json;

namespace AIFRS.Core;

/// <summary>A holding read from a statement. Its transactions are passed back untouched.</summary>
public sealed record Holding
{
    public string Isin { get; init; } = "";
    public string Name { get; init; } = "";
    /// <summary>What the statement printed beside the row; for checking, never stored.</summary>
    public string? ReadAs { get; init; }
    public double Units { get; init; }
    public double? Price { get; init; }
    public string? PriceDate { get; init; }
    public double? Value { get; init; }
    public double? Cost { get; init; }
    public double? TypedCost { get; init; }
    public double OpeningUnits { get; init; }
    public List<JsonElement> Transactions { get; init; } = [];
    public string Source { get; init; } = "summary";
    public List<string> Checks { get; init; } = [];
    public double? DematUnits { get; init; }
    public double? FolioUnits { get; init; }

    /// <summary>Neither AMFI's nor NSE's list names it.</summary>
    public bool Unnamed => Name.StartsWith("Unnamed holding", StringComparison.Ordinal);
}

public sealed record Statement
{
    public string Source { get; init; } = "";
    public string? AsOf { get; init; }
    public List<Holding> Holdings { get; init; } = [];
    public List<string> Unmatched { get; init; } = [];
    public double? Total { get; init; }
}

public sealed record Held
{
    public string? AsOf { get; init; }
    public List<Holding> Holdings { get; init; } = [];
    public bool Temporary { get; init; }
}

public sealed record Gain(double? Cost, string? CostFrom, [property: System.Text.Json.Serialization.JsonPropertyName("gain")] double? Amount, double? YearlyReturnPct, string? WhyNoYearlyReturn);

public sealed record HoldingRecord(double Years, double YearlyPct, string Benchmark, double BenchmarkYearlyPct);

public sealed record HoldingReport
{
    public string Isin { get; init; } = "";
    public string Name { get; init; } = "";
    public double Units { get; init; }
    public string AssetClass { get; init; } = "";
    public double? Value { get; init; }
    public string? ValueDate { get; init; }
    public bool ValueFromStatement { get; init; }
    public double SharePct { get; init; }
    public Gain Gain { get; init; } = new(null, null, null, null, null);
    public HoldingRecord? Record { get; init; }
    public List<string> Checks { get; init; } = [];
}

public sealed record Excluded(string Name, double SharePct);

public sealed record HeldBacktest
{
    public string Start { get; init; } = "";
    public string End { get; init; } = "";
    public double Years { get; init; }
    public string BenchmarkLabel { get; init; } = "";
    public PortfolioStats Portfolio { get; init; } = new();
    public PortfolioStats? Benchmark { get; init; }
    public List<YearReturn> CalendarYears { get; init; } = [];
    public List<Excluded> Excluded { get; init; } = [];
}

public sealed record HoldingsReport
{
    public string? AsOf { get; init; }
    public double TotalValue { get; init; }
    public List<HoldingReport> Holdings { get; init; } = [];
    public Dictionary<string, double> Mix { get; init; } = [];
    public HeldBacktest? Backtest { get; init; }
    public List<string> Notes { get; init; } = [];
}

public sealed record HoldingsGoal
{
    public double Value { get; init; }
    public Dictionary<string, double> Mix { get; init; } = [];
    public Dictionary<string, double> TargetMix { get; init; } = [];
    public string GoalLabel { get; init; } = "";
    public double HorizonYears { get; init; }
    public GoalOutcome? GoalOutcome { get; init; }
    public List<Excluded> Excluded { get; init; } = [];
    public List<string> Notes { get; init; } = [];
}

/// <summary>The request an AI provider would get, exactly, and the id that agrees to it.</summary>
public sealed record AiPreview(string Id, string Request);

public sealed record AiCommentary(string Commentary, string Model);

/// <summary>
/// What was read from a statement, while the investor checks and corrects it.
/// Nothing is kept until they say so.
/// </summary>
public sealed class StatementReview(Statement statement)
{
    public List<Holding> Holdings { get; } = [.. statement.Holdings];

    public Statement Corrected => statement with { Holdings = [.. Holdings] };

    public IReadOnlyList<string> Unmatched => statement.Unmatched;

    /// <summary>The holdings' total beside the statement's own.</summary>
    public string Totals
    {
        get
        {
            var read = Holdings.Sum(h => h.Value ?? 0);
            var unvalued = Holdings.Count(h => h.Value is null);
            var without = unvalued > 0 ? $" ({unvalued} without a value)" : "";
            if (statement.Total is not { } printed)
            {
                return $"The holdings below add up to {Format.Inr(read)}{without}. The statement's own total was not found.";
            }

            // Statements round each line, so a few rupees are no difference.
            var verdict = Math.Abs(read - printed) <= Math.Max(10, printed * 0.001)
                ? "They agree."
                : "They differ: check the holdings and the lines that were not understood.";
            return $"The holdings below add up to {Format.Inr(read)}{without}; the statement says {Format.Inr(printed)}. {verdict}";
        }
    }

    /// <summary>A number of units or rupees, zero or more.</summary>
    internal static double? Count(string typed) =>
        ProfileForm.Number(typed) is { } n && n >= 0 && n <= 1e13 ? n : null;

    /// <summary>The investor's own name for a holding no list names; blank leaves it.</summary>
    public void SetName(string isin, string typed)
    {
        var at = Holdings.FindIndex(h => h.Isin == isin);
        var name = typed.Trim();
        if (at >= 0 && name.Length > 0)
        {
            Holdings[at] = Holdings[at] with { Name = name.Length > 200 ? name[..200] : name };
        }
    }

    public void Remove(string isin) => Holdings.RemoveAll(h => h.Isin == isin);

    /// <summary>Changes a holding's units, or says what is wrong with what was typed.</summary>
    public string? SetUnits(string isin, string typed)
    {
        if (Count(typed) is not { } units)
        {
            return "Enter the number of units or shares.";
        }

        var at = Holdings.FindIndex(h => h.Isin == isin);
        var holding = Holdings[at];
        if (units != holding.Units)
        {
            // The printed value was for the printed units.
            var value = holding.Price is { } price ? price * units : (double?)null;
            Holdings[at] = holding with { Units = units, Value = value };
        }

        return null;
    }

    /// <summary>Adds a holding the statement reader missed, or says why it cannot.</summary>
    public string? Add(string isin, string name, string units)
    {
        isin = isin.Trim().ToUpperInvariant();
        if (Portfolios.IsinProblem(isin) is { } problem)
        {
            return problem;
        }

        if (Holdings.Any(h => h.Isin == isin))
        {
            return "That ISIN is already listed.";
        }

        if (string.IsNullOrWhiteSpace(name) || Count(units) is not { } count || count == 0)
        {
            return "Enter a name and the number of units or shares.";
        }

        Holdings.Add(new Holding { Isin = isin, Name = name.Trim(), Units = count });
        return null;
    }
}

/// <summary>What the portfolio screens say. They describe holdings, never what to do with them.</summary>
public static class Portfolios
{
    public const string Privacy =
        "The statement is read on this PC, without AI. Your PAN, name, address, contacts, nominees, bank, demat "
        + "and folio details are not kept. The PDF and its password are not stored. To price your holdings the app "
        + "asks price services about those funds and shares.";

    public const string AskFirst =
        "An AI provider can describe your portfolio. It gets only the text shown below: fund and share names, "
        + "percentages and results, with no personal details, rupee amounts, units or transactions. "
        + "The provider may charge you.";

    public static string? IsinProblem(string isin) =>
        isin.Length == 12 && isin.StartsWith("IN", StringComparison.Ordinal) && isin.All(char.IsAsciiLetterOrDigit)
            ? null
            : "An ISIN is 12 letters and digits and begins with IN. It is printed on your statement.";

    /// <summary>The cost the investor typed, blank to clear it; null holding list when it cannot be read.</summary>
    public static IReadOnlyList<Holding>? WithCost(Held held, string isin, string typed)
    {
        double? cost = null;
        if (!string.IsNullOrWhiteSpace(typed))
        {
            if (StatementReview.Count(typed) is not { } amount)
            {
                return null;
            }

            cost = amount;
        }

        return [.. held.Holdings.Select(h => h.Isin == isin ? h with { TypedCost = cost } : h)];
    }

    /// <summary>
    /// What a plan check-in would start from: today, the holdings' value, and the
    /// money put in where every holding's cost is known.
    /// </summary>
    public static (string Date, string Value, string Invested) CheckIn(HoldingsReport report, DateOnly today)
    {
        var costs = report.Holdings.Select(h => h.Gain.Cost).ToList();
        var invested = costs.Count > 0 && costs.All(c => c is not null) ? Whole(costs.Sum(c => c!.Value)) : "";
        return (today.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture), Whole(report.TotalValue), invested);

        static string Whole(double amount) => Math.Round(amount).ToString("0", CultureInfo.InvariantCulture);
    }

    public static IReadOnlyList<Block> Build(HoldingsReport report)
    {
        var blocks = new List<Block>
        {
            new Facts(
            [
                ("Value", Format.Inr(report.TotalValue)), ("Statement dated", report.AsOf is { } dated ? Format.Day(dated) : "Unknown"),
                ("Holdings", report.Holdings.Count.ToString(CultureInfo.InvariantCulture)),
            ]),
            new Section("Your holdings", "How each one has performed"),
            new Table(
                ["Holding", "Class", "Value", "Share", "Gain", "Your yearly return", "Its yearly return", "Benchmark's"],
                [.. report.Holdings.Select(Row)]),
        };

        foreach (var holding in report.Holdings)
        {
            var notes = new List<string>(holding.Checks);
            if (holding.Gain.YearlyReturnPct is null && holding.Gain.WhyNoYearlyReturn is { } why)
            {
                notes.Add(why);
            }

            if (holding.ValueFromStatement)
            {
                notes.Add(holding.Value is null ? "No value is known." : $"The value is the statement's own, of {(holding.ValueDate is { } day ? Format.Day(day) : "its date")}.");
            }

            if (holding.Record is { } record)
            {
                notes.Add($"Past returns are over {Format.Years(record.Years)}, against {record.Benchmark}.");
            }

            if (notes.Count > 0)
            {
                blocks.Add(new Subheading(holding.Name));
                blocks.Add(new Bullets(notes));
            }
        }

        blocks.Add(new Section("Asset mix"));
        blocks.Add(new Allocation([.. report.Mix.Select(m => (Format.AssetClass(m.Key), m.Value))]));
        if (report.Backtest is { } backtest)
        {
            blocks.Add(new Section("Backtest of today's mix", $"{Format.Day(backtest.Start)} to {Format.Day(backtest.End)}, rebalanced yearly, against {backtest.BenchmarkLabel}"));
            blocks.Add(new Table(
                ["Measure", "Today's mix", "Benchmark"],
                [.. Measures.Select(m => (IReadOnlyList<string>)
                    [m.Name, Format.Pct(m.Of(backtest.Portfolio)), Format.Pct(backtest.Benchmark is { } b ? m.Of(b) : null)])]));
            if (backtest.Excluded.Count > 0)
            {
                blocks.Add(new Warning("Left out for want of price history: " + Named(backtest.Excluded) + "."));
            }
        }

        blocks.AddRange(report.Notes.Select(n => new Note(n)));
        blocks.Add(new Note("Past performance does not guarantee future results."));
        blocks.Add(new Note(Legal.Disclaimer));
        return blocks;
    }

    public static IReadOnlyList<Block> Build(HoldingsGoal goal)
    {
        var blocks = new List<Block>
        {
            new Facts(
            [
                ("Goal", goal.GoalLabel), ("Horizon", Format.Years(goal.HorizonYears)),
                ("Chosen holdings are worth", Format.Inr(goal.Value)),
            ]),
            new Table(
                ["Asset class", "Chosen holdings", "The goal's target mix", "Difference"],
                [.. goal.Mix.Keys.Union(goal.TargetMix.Keys).Order(StringComparer.Ordinal).Select(c =>
                {
                    var held = goal.Mix.GetValueOrDefault(c);
                    var target = goal.TargetMix.GetValueOrDefault(c);
                    return (IReadOnlyList<string>)
                        [Format.AssetClass(c), Format.Pct(held), Format.Pct(target), Format.SignedPct(held - target) + " points"];
                })]),
        };
        if (goal.GoalOutcome is { } outcome)
        {
            Results.Outcome(blocks, outcome);
        }

        if (goal.Excluded.Count > 0)
        {
            blocks.Add(new Warning("Without enough price history: " + Named(goal.Excluded) + "."));
        }

        blocks.AddRange(goal.Notes.Select(n => new Note(n)));
        blocks.Add(new Note(Legal.Disclaimer));
        return blocks;
    }

    public static IReadOnlyList<Block> Build(AiCommentary commentary) =>
    [
        new Note($"Written by {commentary.Model}, from the text you agreed to send."),
        new Report(Markdown.Parse(Legal.WithDisclaimer(commentary.Commentary))),
    ];

    private static readonly (string Name, Func<PortfolioStats, double> Of)[] Measures =
    [
        ("Yearly return", s => s.CagrPct), ("Volatility", s => s.VolatilityPct), ("Largest fall", s => s.MaxDrawdownPct),
    ];

    private static string Named(IEnumerable<Excluded> excluded) =>
        string.Join(", ", excluded.Select(e => $"{e.Name} ({Format.Pct(e.SharePct)} of the value)"));

    private static IReadOnlyList<string> Row(HoldingReport h) =>
    [
        h.Name, Format.AssetClass(h.AssetClass), Format.Inr(h.Value), Format.Pct(h.SharePct), Format.Inr(h.Gain.Amount),
        Format.Pct(h.Gain.YearlyReturnPct), Format.Pct(h.Record?.YearlyPct), Format.Pct(h.Record?.BenchmarkYearlyPct),
    ];
}

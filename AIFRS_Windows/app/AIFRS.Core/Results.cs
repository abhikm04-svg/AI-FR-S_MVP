using System.Globalization;

namespace AIFRS.Core;

/// <summary>The results screen of one run, top to bottom.</summary>
public static class Results
{
    private const int MinPeriodsForVerdict = 3;
    private const int TopPerGroup = 3;
    private const string HistoryNote = "Figures marked (history) use the full price history available; those marked (1Y) the last year.";
    private const string GoalFitHelp = "0-100 fit with your goal, within the asset class";
    public const string LoadingPrices = "Loading price history…";
    public const string NoPrices = "No price history available for the top picks yet.";

    private static readonly Dictionary<string, string> WeightLabels = new()
    {
        ["max_drawdown_pct"] = "Shallow drawdowns",
        ["sortino_ratio"] = "Sortino ratio",
        ["vol_hist_pct"] = "Low volatility",
        ["worst_rolling_1y_pct"] = "Worst 1-year result",
        ["rolling_1y_positive_pct"] = "Share of profitable years",
        ["cagr_pct"] = "Long-run return (CAGR)",
        ["sharpe_hist"] = "Sharpe ratio",
        ["calmar_ratio"] = "Calmar ratio",
    };

    public static IReadOnlyList<Block> Build(
        SessionDetail session, IReadOnlyDictionary<string, List<PricePoint>>? history, DateOnly? today = null)
    {
        var blocks = new List<Block>
        {
            new Title("Analysis report"),
            new Note(session.ReportSource.Length > 0
                ? $"Commentary written by {session.ReportSource}. Figures computed on this PC."
                : "Written without AI. Figures computed on this PC."),
        };
        AtAGlance(blocks, session);
        // First after the summary: it is what most people come for.
        Portfolio(blocks, session.Portfolio, session.GoalAssessment);
        var report = Markdown.Parse(Legal.WithDisclaimer(session.FinalThesis, Legal.For(session.ReportSource)));
        blocks.Add(new Report(session.Backtest?.Rebalancing is null ? report : WithoutAssumptions(report)));
        if (session.GoalAssessment is { } goal)
        {
            GoalFit(blocks, goal, session.Portfolio.Count > 0);
        }

        if (session.Overlap is { } overlap)
        {
            OverlapBlocks(blocks, overlap);
        }

        if (session.Backtest is { } backtest)
        {
            BacktestBlocks(blocks, backtest);
            if (backtest.Rebalancing is { } rebalancing)
            {
                RebalancingCost(blocks, rebalancing, today ?? DateOnly.FromDateTime(DateTime.Today));
            }

            if (backtest.GoalOutcome is { } outcome)
            {
                Outcome(blocks, outcome);
            }

            if (backtest.OutOfSample is { } sample)
            {
                OutOfSampleBlocks(blocks, sample, backtest.BenchmarkLabel);
            }

            if (backtest.ScreenValidation is { } validation)
            {
                Validation(blocks, validation);
            }
        }

        RateBlocks(blocks, session);
        Screened(blocks, session, history);
        // Again at the foot, so the end of the screen carries it too.
        blocks.Add(new Section("Disclaimer"));
        blocks.Add(new Note(Legal.For(session.ReportSource)));
        return blocks;
    }

    /// <summary>On screen the assumptions are folded under the backtest, so the report does not list
    /// them a second time; copies and saved files keep them.</summary>
    private static IReadOnlyList<MarkdownLine> WithoutAssumptions(IReadOnlyList<MarkdownLine> lines)
    {
        var inside = false;
        return [.. lines.Where(line =>
        {
            if (line.Kind is LineKind.Heading or LineKind.Rule)
            {
                inside = line.Text == "Tax Assumptions and Sources";
            }

            return !inside;
        })];
    }

    /// <summary>The report and illustrative portfolio as text, for copying or saving.</summary>
    public static string Export(SessionDetail session, DateOnly? today = null)
    {
        var text = session.FinalThesis.TrimEnd();
        // The tables go before the disclaimer, which stays last.
        var at = text.LastIndexOf("\n---\n\n# **Disclaimer**", StringComparison.Ordinal);
        var body = at < 0 ? text : text[..at].TrimEnd();
        if (session.Overlap is { } overlap)
        {
            body += OverlapText(overlap);
        }

        body += RateText(session);

        body += InflationText(session.Backtest?.GoalOutcome) + MonthlyText(session.Backtest?.GoalOutcome)
            + TaxText(session.Backtest, today ?? DateOnly.FromDateTime(DateTime.Today));
        return Legal.WithDisclaimer(PortfolioText(session) + body, Legal.For(session.ReportSource));
    }

    private static void GoalFit(List<Block> blocks, GoalAssessment goal, bool besidePortfolio)
    {
        blocks.Add(new Section("Goal fit", $"{goal.GoalLabel} · {Format.Years(goal.HorizonYears)} horizon"));
        blocks.Add(new Subheading("Target allocation"));
        blocks.Add(new Facts([.. MixParts
            .Select(c => (Class: c, Target: goal.TargetMix.GetValueOrDefault(c), Ideal: goal.IdealMix.GetValueOrDefault(c)))
            .Where(r => r.Target > 0 || r.Ideal > 0)
            .Select(r => (
                Format.AssetClass(r.Class),
                Format.Pct(r.Target, 0) + (r.Target == r.Ideal ? "" : $" (ideal {Format.Pct(r.Ideal, 0)})")))]));
        blocks.Add(new Subheading("Limits applied"));
        var tightened = goal.EffectiveMaxVolatilityPct < goal.UserVolatilityCapPct;
        blocks.Add(new Facts(
        [
            ("Max volatility", Format.Pct(goal.EffectiveMaxVolatilityPct, 0) + (tightened ? " (tightened)" : "")),
            ("Your risk band", "up to " + Format.Pct(goal.UserVolatilityCapPct, 0)),
            ("This goal allows", "up to " + Format.Pct(goal.GoalVolatilityCapPct, 0)),
            ("Worst drawdown", Format.Pct(goal.MaxDrawdownLimitPct, 0)),
            ("Minimum history", Format.Years(goal.MinHistoryYears)),
            ("Passed the screen", $"{goal.CandidatesEligible} of {goal.CandidatesConsidered}"),
        ]));
        blocks.Add(new Subheading("What the ranking rewards"));
        blocks.Add(new Facts([.. goal.ScoreWeights
            .OrderByDescending(w => w.Value)
            .Select(w => (WeightLabels.GetValueOrDefault(w.Key, w.Key), Format.Pct(w.Value * 100, 0)))]));
        if (goal.Constraints.Count > 0)
        {
            blocks.Add(new Bullets(goal.Constraints));
        }

        // The one about gold alone is beside the portfolio, where there is one.
        blocks.AddRange(goal.Warnings.Where(w => !(besidePortfolio && IsGoldOnly(w))).Select(w => new Warning(w)));
    }

    /// <summary>The engine's warning that the whole portfolio is gold, by how it begins.</summary>
    private static bool IsGoldOnly(string warning) =>
        warning.StartsWith("Everything in this portfolio is in one asset: gold.", StringComparison.Ordinal);

    public const string PortfolioTitle = "Suggested portfolio";

    public const string PortfolioMeans =
        "An illustrative mix for this goal, worked out by fixed rules. It is not financial advice.";

    private static readonly string[] Classes = ["equity", "debt", "gold"];

    /// <summary>Everything a mix is made of: the classes, and any money not invested.</summary>
    internal static readonly string[] MixParts = [.. Classes, "cash"];

    /// <summary>Equity, debt, then gold, each with its holdings from the largest.</summary>
    private static SuggestedTable Suggested(List<Position> positions)
    {
        var amounts = positions.Any(p => p.AmountInr is not null);
        var monthly = positions.Any(p => p.SipInr is not null);
        string? Money(IEnumerable<double?> parts, bool shown) => shown ? Format.Inr(parts.Sum(v => v ?? 0)) : null;
        var classes = positions
            .GroupBy(p => p.AssetClass)
            .OrderBy(g => Array.IndexOf(Classes, g.Key) is var at && at < 0 ? Classes.Length : at)
            .Select(g => new SuggestedClass(
                Format.AssetClass(g.Key),
                g.Sum(p => p.WeightPct),
                Money(g.Select(p => p.AmountInr), amounts),
                Money(g.Select(p => p.SipInr), monthly),
                [.. g.OrderByDescending(p => p.WeightPct).Select(p => new SuggestedHolding(
                    p.Name,
                    Detail(p),
                    p.WeightPct,
                    p.AmountInr is null ? null : Format.Inr(p.AmountInr),
                    p.SipInr is null ? null : Format.Inr(p.SipInr)))]))
            .ToList();
        return new SuggestedTable(
            classes,
            Money(positions.Select(p => p.AmountInr), amounts),
            Money(positions.Select(p => p.SipInr), monthly));
    }

    private static string Detail(Position p) => p.AssetClass == "cash" ? "earns 0%" : string.Join(" · ", new[]
    {
        p.InstrumentType,
        // A fund's code number means nothing to a person; the tables below keep it.
        p.Ticker.All(char.IsAsciiDigit) ? "" : p.Ticker,
        p.GoalScore is null ? "" : $"goal fit {Format.Num(p.GoalScore, 0)}",
    }.Where(part => part.Length > 0));

    /// <summary>Which of the three classes the portfolio does without, so a gap is never silent.</summary>
    private static IEnumerable<string> LeftOut(List<Position> positions, GoalAssessment? goal) =>
        Classes
            .Where(c => positions.All(p => p.AssetClass != c))
            .Select(c =>
            {
                var none = $"No {Format.AssetClass(c).ToLowerInvariant()} here";
                if (!(goal?.IdealMix.GetValueOrDefault(c) > 0))
                {
                    return none + ": this goal's mix holds none.";
                }

                // Only where a warning does name the class: a small share is left out without one.
                return none + ", though this goal's mix would hold some."
                    + (goal.Warnings.Any(w => !IsGoldOnly(w) && w.Contains(c, StringComparison.OrdinalIgnoreCase)) ? " Goal fit, further down, says why." : "");
            });

    private static void Portfolio(List<Block> blocks, List<Position> positions, GoalAssessment? goal)
    {
        if (positions.Count == 0)
        {
            return;
        }

        blocks.Add(new Section(PortfolioTitle, PortfolioMeans));
        blocks.AddRange((goal?.Warnings ?? []).Where(IsGoldOnly).Select(w => new Warning(w)));
        var table = Suggested(positions);
        blocks.Add(new Allocation([.. table.Classes.Select(c => (c.Name, c.Percent))]));
        blocks.Add(table);
        blocks.AddRange(LeftOut(positions, goal).Select(line => new Note(line)));
    }

    /// <summary>The same table as text, at the head of a copied or saved report.</summary>
    private static string PortfolioText(SessionDetail session)
    {
        if (session.Portfolio.Count == 0)
        {
            return "";
        }

        var table = Suggested(session.Portfolio);
        static string Money(string? amount, string? monthly) =>
            (amount is null ? "" : $", {amount}") + (monthly is null ? "" : $", {monthly} a month");
        var lines = new List<string> { $"# **{PortfolioTitle}**" };
        if (session.GoalAssessment is { } goal)
        {
            lines.Add($"{goal.GoalLabel} · {Format.Years(goal.HorizonYears)}");
        }

        lines.Add(PortfolioMeans);
        lines.AddRange((session.GoalAssessment?.Warnings ?? []).Where(IsGoldOnly).Select(w => $"\n**{w}**"));
        foreach (var group in table.Classes)
        {
            lines.Add("");
            lines.Add($"**{group.Name}: {Format.Pct(group.Percent)}{Money(group.Amount, group.Monthly)}**");
            lines.AddRange(group.Holdings.Select(h =>
                $"- {h.Name} ({h.Detail}): {Format.Pct(h.Percent)}{Money(h.Amount, h.Monthly)}"));
        }

        if (table.Amount is not null || table.Monthly is not null)
        {
            lines.Add("");
            lines.Add($"**Total{Money(table.Amount, table.Monthly)}**");
        }

        lines.AddRange(LeftOut(session.Portfolio, session.GoalAssessment));
        return string.Join("\n", lines) + "\n\n";
    }

    private const string OverlapMethod =
        "For two funds: the sum, over every company's shares both hold, of the smaller of the two weights. "
        + "From the month-end portfolios the fund houses publish.";

    private static string Month(string? date) =>
        DateOnly.TryParseExact(date, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var day)
            ? day.ToString("d MMM yyyy", CultureInfo.InvariantCulture)
            : "-";

    private static string Holdings(OverlapFund fund) =>
        fund.UnknownBecause is { } why ? $"Unknown. {why}"
        : $"As on {Month(fund.AsOf)}" + (fund.Opened ? ", from a file you opened" : "") + (fund.Old ? " (out of date)" : "");

    private static string Shared(OverlapPair pair) =>
        pair.OverlapPct is null ? "-"
        : pair.LargestShared.Count == 0 ? "None"
        : string.Join(", ", pair.LargestShared.Select(s => $"{s.Name} {Format.Pct(s.SmallerPct)}"));

    private static string OverlapOf(OverlapPair pair) =>
        pair.OverlapPct is null ? "Unknown" : Format.Pct(pair.OverlapPct);

    private static string UnknownHoldings(Overlap overlap) =>
        $"Equity funds making up {Format.Pct(overlap.UnknownPct)} of the portfolio have unknown holdings "
        + "and are left out of the figures below. Unknown does not mean no overlap.";

    private const string LargestHeading = "Largest companies across funds and direct shares";

    private static void OverlapBlocks(List<Block> blocks, Overlap overlap)
    {
        blocks.Add(new Section("Fund overlap", OverlapMethod));
        blocks.Add(new Table(
            ["Equity fund", "Holdings"],
            [.. overlap.Funds.Select(f => (IReadOnlyList<string>)[f.Name, Holdings(f)])]));
        if (overlap.UnknownPct > 0)
        {
            blocks.Add(new Warning(UnknownHoldings(overlap)));
        }

        // By the funds, not the rounded percentage: a very small holding can be unknown too.
        if (overlap.Funds.Exists(f => f.UnknownBecause is not null && !f.NoFile))
        {
            blocks.Add(new HoldingsFiles(overlap));
        }

        if (overlap.Pairs.Count > 0)
        {
            blocks.Add(new Table(
                ["First fund", "Second fund", "Overlap", "Largest shared"],
                [.. overlap.Pairs.Select(p => (IReadOnlyList<string>)[p.First, p.Second, OverlapOf(p), Shared(p)])]));
        }

        if (overlap.LargestStocks.Count > 0)
        {
            blocks.Add(new Subheading(LargestHeading));
            blocks.Add(new Table(
                ["Company", "Of the portfolio", "Through funds", "Held directly"],
                [.. overlap.LargestStocks.Select(s => (IReadOnlyList<string>)
                    [s.Name, Format.Pct(s.PortfolioPct, 2), Format.Pct(s.ThroughFundsPct, 2), Format.Pct(s.HeldDirectlyPct, 2)])]));
        }

        blocks.AddRange(overlap.Notes.Select(n => new Note(n)));
    }

    private static string OverlapText(Overlap overlap)
    {
        var lines = new List<string> { "", "", "# **Fund overlap**", OverlapMethod };
        lines.AddRange(overlap.Funds.Select(f => $"- {f.Name}: {Holdings(f)}"));
        if (overlap.UnknownPct > 0)
        {
            lines.Add(UnknownHoldings(overlap));
        }

        lines.AddRange(overlap.Pairs.Select(p =>
            $"- {p.First} and {p.Second}: overlap {OverlapOf(p)}"
            + (p.LargestShared.Count > 0 ? $" ({Shared(p)})" : "")));
        if (overlap.LargestStocks.Count > 0)
        {
            lines.Add(LargestHeading + ":");
        }

        lines.AddRange(overlap.LargestStocks.Select(s =>
            $"- {s.Name}: {Format.Pct(s.PortfolioPct, 2)} of the portfolio"));
        lines.AddRange(overlap.Notes);
        return string.Join("\n", lines);
    }

    private const string RatesMethod =
        "Past years are judged by the safe return of their own time. No rate is used to predict share prices.";

    internal static string Dated(Rate rate) =>
        $"{rate.Source}, {Month(rate.AsOf)}"
        + (rate.Old ? " (old: enter a newer figure on the goal screen)" : "")
        + (rate.NotUpdated ? " (a newer figure could not be downloaded)" : "");

    private static string? RealReturns(AfterInflation? real) => real is null ? null
        : $"After inflation of {Format.Pct(real.InflationPct, 2)} a year over the same period, the portfolio's yearly "
          + $"return was {Format.Pct(real.PortfolioPct, 2)}"
          + (real.BenchmarkPct is { } bench ? $" and the benchmark's {Format.Pct(bench, 2)}." : ".");

    private static string Change(Scenario s) =>
        $"{(s.About == "rates" ? "Interest rates" : "Inflation")} {Math.Abs(s.ChangePoints):0.##} "
        + $"{(Math.Abs(s.ChangePoints) == 1 ? "point" : "points")} {(s.ChangePoints > 0 ? "higher" : "lower")}";

    private static string Chance(Scenario s, GoalOutcome? outcome)
    {
        if (s.ProbabilityOfTarget is not { } chance)
        {
            return "-";
        }

        // A change in inflation can move the target past the money put in, so only certainty is renamed.
        var written = Format.FractionPct(chance);
        return written == "100%" && outcome?.NeedsNoGrowth == true ? GoalOutcome.NoGrowthNeeded : written;
    }

    private static string Money(double? value) => value is { } amount ? Format.Inr(amount) : "-";

    private static void RateBlocks(List<Block> blocks, SessionDetail session)
    {
        if (session.Rates is not { } used)
        {
            return;
        }

        blocks.Add(new Section("Interest and inflation rates", RatesMethod));
        blocks.Add(new Table(
            ["Rate", "Value", "Source and date"],
            [.. used.Rates.Select(r => (IReadOnlyList<string>)[r.Label, Format.Pct(r.ValuePct, 2), Dated(r)])]));
        if (RealReturns(session.AfterInflation) is { } real)
        {
            blocks.Add(new Note(real));
        }

        if (session.Scenarios is { } scenarios)
        {
            blocks.Add(new Subheading("If rates or inflation change"));
            blocks.Add(new Table(
                ["Change", "Chance of the target", "Typical value at the end", "In today's rupees"],
                [.. scenarios.List.Select(s => (IReadOnlyList<string>)
                    [Change(s), Chance(s, session.Backtest?.GoalOutcome), Money(s.P50Inr), Money(s.P50TodayInr)])]));
            blocks.AddRange(scenarios.Notes.Select(n => new Note(n)));
        }
    }

    private static string RateText(SessionDetail session)
    {
        if (session.Rates is not { } used)
        {
            return "";
        }

        var lines = new List<string> { "", "", "# **Interest and inflation rates**", RatesMethod };
        lines.AddRange(used.Rates.Select(r => $"- {r.Label}: {Format.Pct(r.ValuePct, 2)} ({Dated(r)})"));
        if (RealReturns(session.AfterInflation) is { } real)
        {
            lines.Add(real);
        }

        if (session.Scenarios is { } scenarios)
        {
            lines.Add("If rates or inflation change:");
            lines.AddRange(scenarios.List.Select(s =>
                $"- {Change(s)}: chance of the target {Chance(s, session.Backtest?.GoalOutcome)}, typical value {Money(s.P50Inr)}, in today's rupees {Money(s.P50TodayInr)}"));
            lines.AddRange(scenarios.Notes);
        }

        return string.Join("\n", lines);
    }

    private static readonly (string Label, Func<PortfolioStats, string> Value)[] StatRows =
    [
        ("Total return", s => Format.SignedPct(s.TotalReturnPct)),
        ("CAGR", s => Format.Pct(s.CagrPct)),
        ("Volatility", s => Format.Pct(s.VolatilityPct)),
        ("Sharpe ratio", s => Ratio(s, s.SharpeRatio)),
        ("Sortino ratio", s => Ratio(s, s.SortinoRatio)),
        ("Calmar ratio", s => Format.Num(s.CalmarRatio)),
        ("Max drawdown", s => Format.Pct(s.MaxDrawdownPct)),
        ("Longest time under water", s => $"{s.MaxDrawdownDays} days"),
        ("Daily VaR (95%)", s => Format.Pct(s.Var95Pct, 2)),
        ("Daily CVaR (95%)", s => Format.Pct(s.Cvar95Pct, 2)),
    ];

    private static string Ratio(PortfolioStats stats, double ratio) =>
        stats.VolatilityPct < AssetMetrics.RatioFloorPct ? "n/a" : Format.Num(ratio);

    private static Table Compare(
        string header, IEnumerable<(string Label, Func<PortfolioStats, string> Value)> rows,
        PortfolioStats portfolio, PortfolioStats? benchmark) =>
        new(
            benchmark is null ? ["Measure", header] : ["Measure", header, "Benchmark"],
            [.. rows.Select(r => (IReadOnlyList<string>)(benchmark is null
                ? [r.Label, r.Value(portfolio)]
                : [r.Label, r.Value(portfolio), r.Value(benchmark)]))]);

    private static void BacktestBlocks(List<Block> blocks, Backtest backtest)
    {
        blocks.Add(new Section(
            "Backtest: portfolio and benchmark",
            $"Growth of ₹100 from {Format.Day(backtest.Start)} to {Format.Day(backtest.End)}, rebalanced {(backtest.Rebalance == "Annual" ? "once a year" : backtest.Rebalance.ToLowerInvariant())}, against {backtest.BenchmarkLabel}. Hypothetical: past performance does not guarantee future results."));
        var series = new List<(string, IReadOnlyList<PricePoint>)>
        {
            ("Illustrative portfolio", [.. backtest.Curve.Select(p => new PricePoint(p.Date, p.Portfolio))]),
        };
        if (backtest.Curve.Any(p => p.Benchmark is not null))
        {
            series.Add((backtest.BenchmarkLabel,
                [.. backtest.Curve.Where(p => p.Benchmark is not null).Select(p => new PricePoint(p.Date, p.Benchmark!.Value))]));
        }

        blocks.Add(new LineChart("Backtest: illustrative portfolio against its benchmark", series));
        blocks.Add(new Section(
            "Backtest results",
            $"{Format.Num(backtest.Years, 1)} years of history, {Format.Day(backtest.Start)} to {Format.Day(backtest.End)}"));
        blocks.Add(Compare("Portfolio", StatRows, backtest.Portfolio, backtest.Benchmark));
        if (new[] { backtest.Portfolio, backtest.Benchmark }.Any(s => s?.VolatilityPct < AssetMetrics.RatioFloorPct))
        {
            blocks.Add(new Note(AssetMetrics.FloorNote));
        }
        if (backtest.Relative is { } relative)
        {
            blocks.Add(new Subheading("Against the benchmark"));
            blocks.Add(new Facts(
            [
                ("Alpha (per year)", Format.SignedPct(relative.AlphaPct)),
                ("Beta", Format.Num(relative.Beta)),
                ("Tracking error", Format.Pct(relative.TrackingErrorPct)),
                ("Information ratio", Format.Num(relative.InformationRatio)),
                ("Up-market capture", Format.FractionPct(relative.UpCapture)),
                ("Down-market capture", Format.FractionPct(relative.DownCapture)),
                ("Correlation", Format.Num(relative.Correlation)),
            ]));
            blocks.Add(new Note("Alpha is the return per year beyond what the benchmark explains."));
        }

        var years = backtest.CalendarYears;
        if (years.Count > 0)
        {
            var benchmark = backtest.Benchmark is not null;
            blocks.Add(new Subheading("Calendar-year returns"));
            blocks.Add(new Table(
                benchmark ? ["Year", "Portfolio", "Benchmark"] : ["Year", "Portfolio"],
                [.. years.Select((row, i) =>
                {
                    var year = row.Year.ToString(CultureInfo.InvariantCulture)
                        + (i == 0 || i == years.Count - 1 ? "*" : "");
                    return (IReadOnlyList<string>)(benchmark
                        ? [year, Format.SignedPct(row.PortfolioPct), Format.SignedPct(row.BenchmarkPct)]
                        : [year, Format.SignedPct(row.PortfolioPct)]);
                })]));
            blocks.Add(new Note("* The first and last years may cover only part of the year."));
        }

        if (backtest.PortfolioNotes.Count > 0)
        {
            blocks.Add(new Bullets(backtest.PortfolioNotes));
        }

        if (backtest.Limitations.Count > 0)
        {
            blocks.Add(new Subheading("What this backtest cannot tell you"));
            blocks.Add(new Bullets(backtest.Limitations));
        }
    }

    public static void Outcome(List<Block> blocks, GoalOutcome outcome)
    {
        blocks.Add(new Section(
            "Will it reach your goal?",
            $"{outcome.Paths.ToString("N0", CultureInfo.InvariantCulture)} simulated paths over {Format.Years(outcome.HorizonYears)}, resampled from this portfolio's own history"));
        blocks.Add(OutcomeCards(outcome));
        if (outcome.TargetInr is { } aimed && (outcome.InvestedInr ?? outcome.StartValueInr) is { } paid && aimed <= paid)
        {
            blocks.Add(new Warning(
                $"The target, {Format.Inr(aimed)}, is no more than the {Format.Inr(paid)} put in, so reaching it needs no growth. Check the amounts."));
        }

        if (outcome is { AssumedReturnPct: { } assumed, HistoryReturnPct: { } history } && assumed < history)
        {
            blocks.Add(new Note(
                $"The tested years returned {Format.Pct(history)} a year. That is more than this mix is assumed to earn over the long run, so the simulation uses {Format.Pct(assumed)}."));
        }

        if (outcome.MonthlySipInr is { } sip)
        {
            var now = outcome.StartValueInr is { } capital ? $"{Format.Inr(capital)} now and " : "";
            var rising = outcome.StepUpPct is { } step ? $", rising {Percent(step)}% a year" : "";
            var aim = outcome.TargetInr is { } goal ? $" Target {Format.Inr(goal)}." : "";
            blocks.Add(new Note($"Simulated: {now}{Format.Inr(sip)} a month{rising}.{aim}"));
            var yearly = outcome.StepUpPct is null ? "" : " and stepped up every 12 months";
            blocks.Add(new Note($"The monthly amount is invested at the start of each month{yearly}."));
        }
        else if (outcome is { TargetInr: { } target, StartValueInr: { } start })
        {
            blocks.Add(new Note($"Starting from {Format.Inr(start)}; target {Format.Inr(target)}."));
        }

        if (InflationNote(outcome) is { } inflation)
        {
            blocks.Add(new Note(inflation));
        }

        AfterTaxOutcome(blocks, outcome);
        NeededMonthly(blocks, outcome);

        blocks.Add(new Note("Simulated outcomes are not forecasts: they reuse past returns, which may not repeat."));
    }

    /// <summary>
    /// The report's section shows the figures before tax and costs beside its table of those
    /// after. The sliders have no such table, so <paramref name="afterFirst"/> puts the
    /// after-tax figure on the card, as at the top of the report.
    /// </summary>
    private static Cards OutcomeCards(GoalOutcome outcome, bool afterFirst = false)
    {
        var after = afterFirst ? outcome.AfterTax : null;
        var cards = new List<(string, string, string)>();
        if (outcome.ProbabilityOfTarget is { } chance)
        {
            cards.Add(after?.ProbabilityOfTarget is { } left
                ? ("Chance of reaching", outcome.Chance(left), $"{outcome.TargetDescription} · {After} · {outcome.Chance(chance)} before them")
                : ("Chance of reaching", outcome.Chance(chance), $"{outcome.TargetDescription} · {Before}"));
        }

        var loss = Format.FractionPct(outcome.ProbabilityOfLoss);
        cards.Add(after is null
            ? ("Chance of a loss", loss, $"ending below what you put in · {Before}")
            : ("Chance of a loss", Format.FractionPct(after.ProbabilityOfLoss), $"ending below what you put in · {After} · {loss} before them"));
        if (outcome.InvestedInr is { } invested)
        {
            cards.Add(("Money put in", Format.Inr(invested), $"over {Format.Years(outcome.HorizonYears)}"));
        }

        foreach (var (title, note, multiple, amount, today, taxed) in new[]
        {
            ("Poor case", "10th percentile", outcome.P10Multiple, outcome.P10Inr, outcome.P10TodayInr, after?.Poor),
            ("Typical case", "median", outcome.P50Multiple, outcome.P50Inr, outcome.P50TodayInr, after?.Typical),
            ("Good case", "90th percentile", outcome.P90Multiple, outcome.P90Inr, outcome.P90TodayInr, after?.Good),
        })
        {
            var times = Format.Num(multiple) + "×";
            if (amount is not null && taxed is not null)
            {
                var real = taxed.AfterTodayInr is null ? "" : $"{Format.Inr(taxed.AfterTodayInr)} in today's rupees · ";
                cards.Add((title, Format.Inr(taxed.AfterInr), $"{note} · {After} · {real}{Format.Inr(amount)}, {times}, before them"));
                continue;
            }

            var money = amount is null ? note
                : today is null ? $"{Format.Inr(amount)} · {note}"
                : $"{Format.Inr(amount)} then · {Format.Inr(today)} in today's rupees · {note}";
            cards.Add((title, times, $"{money} · {Before}"));
        }

        return new Cards(cards);
    }

    /// <summary>One line for an answer, also read out by a screen reader when it changes.</summary>
    public static string WhatIfSummary(WhatIfAnswer answer)
    {
        if (answer.GoalOutcome is not { } outcome)
        {
            return "No simulation is possible for these values.";
        }

        var chance = outcome.ProbabilityOfTarget is null ? "" : ChanceLine(outcome) + ". ";
        // The figure after tax and costs comes first wherever there is one, as in the report.
        var typical = outcome is { P50Inr: not null, AfterTax: { } after }
            ? $"{Format.Inr(after.Typical.AfterInr)} after tax and costs"
            : $"{(outcome.P50Inr is { } amount ? Format.Inr(amount) : Format.Num(outcome.P50Multiple) + "×")} {Before}";
        return $"{chance}Typical case: {typical}.";
    }

    private const string Before = "before tax and costs";
    private const string After = "after tax and costs";

    /// <summary>A chance of reaching the target, always with its basis.</summary>
    public static string ChanceLine(GoalOutcome outcome)
    {
        var before = outcome.Chance(outcome.ProbabilityOfTarget);
        return "Chance of reaching the target: " + (outcome.AfterTax?.ProbabilityOfTarget is { } after
            ? $"{outcome.Chance(after)} after tax and costs, {before} before them"
            : $"{before} {Before}");
    }

    /// <summary>What the sliders show: the report's own figures until one is moved.</summary>
    public static IReadOnlyList<Block> WhatIf(WhatIfAnswer answer)
    {
        var blocks = new List<Block>();
        if (answer.GoalOutcome is { } outcome)
        {
            blocks.Add(OutcomeCards(outcome, afterFirst: true));
            if (outcome.AfterTax is { } after)
            {
                List<(string, string)> facts =
                [
                    ("Typical case after tax and costs", Format.Inr(after.Typical.AfterInr)),
                    .. Chances(outcome, after),
                ];
                blocks.Add(new Facts(facts));
            }
        }

        blocks.Add(new Facts([.. MixParts
            .Where(answer.Mix.ContainsKey)
            .Select(c => (Format.AssetClass(c), Format.Pct(answer.Mix[c], 0)))]));
        blocks.AddRange(answer.Notes.Select(n => new Note(n)));
        blocks.Add(new Note("Simulated outcomes are not forecasts: they reuse past returns, which may not repeat."));
        return blocks;
    }

    /// <summary>Before and after, side by side, with what was taken shown separately.</summary>
    private static void AfterTaxOutcome(List<Block> blocks, GoalOutcome outcome)
    {
        if (outcome.AfterTax is not { } after)
        {
            return;
        }

        blocks.Add(new Subheading("After tax and costs, if everything is sold at the end"));
        var today = after.Typical.AfterTodayInr is not null;
        string[] header = ["Case", "Before", "Costs", "Tax", "After"];
        blocks.Add(new Table(
            today ? [.. header, "After, today's rupees"] : header,
            [.. Cases(after).Select(c =>
            {
                string[] row = [c.Name, Format.Inr(c.Case.BeforeInr), Format.Inr(c.Case.CostsInr), Format.Inr(c.Case.TaxInr), Format.Inr(c.Case.AfterInr)];
                return (IReadOnlyList<string>)(today ? [.. row, Format.Inr(c.Case.AfterTodayInr)] : row);
            })]));
        blocks.Add(new Facts(Chances(outcome, after)));
        blocks.Add(new Note("Each column is read from its own set of simulated outcomes. The assumptions are listed under the backtest."));
    }

    private static (string Name, AfterCase Case)[] Cases(AfterTax after) =>
        [("Poor", after.Poor), ("Typical", after.Typical), ("Good", after.Good)];

    private static List<(string, string)> Chances(GoalOutcome outcome, AfterTax after)
    {
        var chances = new List<(string, string)>();
        if (after.ProbabilityOfTarget is { } chance
            && (outcome.Chance(chance) != GoalOutcome.NoGrowthNeeded || outcome.Chance(outcome.ProbabilityOfTarget) != GoalOutcome.NoGrowthNeeded))
        {
            chances.Add(("Chance of reaching, before → after", $"{outcome.Chance(outcome.ProbabilityOfTarget)} → {outcome.Chance(chance)}"));
        }

        chances.Add(("Chance of a loss, before → after", $"{Format.FractionPct(outcome.ProbabilityOfLoss)} → {Format.FractionPct(after.ProbabilityOfLoss)}"));
        return chances;
    }

    private static string? OutOfDate(Rebalancing rebalancing, DateOnly today) =>
        DateOnly.TryParseExact(rebalancing.RulesValidTo, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var end)
            && today > end
            ? $"The tax rules used are for tax year {rebalancing.RulesYear} and may be out of date. Check the current rules."
            : null;

    private static (string, string)[] Rates(Rebalancing rebalancing) =>
    [
        ("Before tax and costs", $"{Format.Pct(rebalancing.BeforeCagrPct)} a year"),
        ("After the costs of rebalancing", $"{Format.Pct(rebalancing.AfterCostsCagrPct)} a year"),
        ("After rebalancing costs and the tax on rebalancing", $"{Format.Pct(rebalancing.AfterTaxCagrPct)} a year"),
    ];

    /// <summary>So that the last figure is not read as the return after all tax.</summary>
    private static string RebalancingMeans(Rebalancing rebalancing) =>
        (rebalancing.BeforeCagrPct == rebalancing.AfterTaxCagrPct ? "The difference is less than 0.01 points a year. " : "")
        + "Only the trades that rebalance each year are counted here. This is not the return after tax: tax on selling at the end is not in it.";

    private static void RebalancingCost(List<Block> blocks, Rebalancing rebalancing, DateOnly today)
    {
        blocks.Add(new Subheading("What yearly rebalancing costs"));
        if (OutOfDate(rebalancing, today) is { } old)
        {
            blocks.Add(new Warning(old));
        }

        blocks.Add(new Facts(Rates(rebalancing)));
        blocks.Add(new Note(RebalancingMeans(rebalancing)));
        blocks.Add(new Fold("Tax and cost assumptions, with their sources", rebalancing.Assumptions));
    }

    /// <summary>The same for an export: an AI report need not repeat any of it.</summary>
    private static string TaxText(Backtest? backtest, DateOnly today)
    {
        if (backtest?.Rebalancing is not { } rebalancing)
        {
            return "";
        }

        var lines = new List<string>();
        if (OutOfDate(rebalancing, today) is { } old)
        {
            lines.Add("- " + old);
        }

        if (backtest.GoalOutcome is { AfterTax: { } after } outcome)
        {
            lines.AddRange(Cases(after).Select(c =>
                $"- {c.Name} case if sold at the end: {Format.Inr(c.Case.BeforeInr)} before, costs {Format.Inr(c.Case.CostsInr)}, tax {Format.Inr(c.Case.TaxInr)}, {Format.Inr(c.Case.AfterInr)} after"));
            lines.AddRange(Chances(outcome, after).Select(c => $"- {c.Item1}: {c.Item2}"));
        }

        lines.AddRange(Rates(rebalancing).Select(r => $"- {r.Item1}: {r.Item2}"));
        lines.Add("- " + RebalancingMeans(rebalancing));
        lines.AddRange(rebalancing.Assumptions.Select(a => "- " + a));
        return "\n\n# **Tax and costs (assumed)**\n" + string.Join("\n", lines);
    }

    /// <summary>The target worked backwards: what monthly amount got there, and how often.</summary>
    private static void NeededMonthly(List<Block> blocks, GoalOutcome outcome)
    {
        if (outcome is not { NeededForInr: { } target, NeededMonthlyInr: { } half, NeededMonthlyLikelyInr: { } likely })
        {
            return;
        }

        var first = outcome.StepUpPct is { } step
            ? $" in the first year, rising {Percent(step)}% a year"
            : "";
        var besides = outcome.StartValueInr is { } capital ? $" besides {Format.Inr(capital)} now" : "";
        blocks.Add(new Subheading($"Monthly amount that reached {Format.Inr(target)} in {Format.Years(outcome.HorizonYears)}"));
        blocks.Add(new Facts(
        [
            ("In half of the simulations", $"{Format.Inr(half)} a month"),
            ("In 8 of 10 simulations", $"{Format.Inr(likely)} a month"),
        ]));
        if (half == 0 || likely == 0)
        {
            blocks.Add(new Note("0 means the amount put in now reached the target without monthly investment."));
        }

        var stepped = outcome.StepUpPct is null ? "" : " and stepped up every 12 months";
        blocks.Add(new Note(
            $"Amounts are per month{first}{besides}, invested at the start of each month{stepped}. "
            + "They come from the same simulation and are not a promise: another run draws new random futures, "
            + "so its chance can differ by a point or two." + PreTax(outcome)));
    }

    /// <summary>Said beside the amounts, since an after-tax table stands just above them.</summary>
    private static string PreTax(GoalOutcome outcome) =>
        outcome.AfterTax is null ? "" : " The amounts are before tax and costs.";

    /// <summary>The target in both kinds of rupees, and the rate that links them.</summary>
    private static string? InflationNote(GoalOutcome outcome)
    {
        // Nothing to say unless some amount was actually converted.
        if (outcome.InflationPct is not { } rate || (outcome.TargetTodayInr ?? outcome.P50TodayInr) is null)
        {
            return null;
        }

        var at = $"at an assumed {Percent(rate)}% inflation a year";
        return (outcome.TargetInr ?? outcome.NeededForInr) is { } then && outcome.TargetTodayInr is { } today
            ? $"Target: {Format.Inr(then)} in {Format.Years(outcome.HorizonYears)} is {Format.Inr(today)} in today's rupees, {at}."
            : $"Amounts in today's rupees are worked out {at}.";
    }

    /// <summary>The same for an export: an AI report need not repeat any of it.</summary>
    private static string InflationText(GoalOutcome? outcome)
    {
        if (outcome is null || InflationNote(outcome) is not { } note)
        {
            return "";
        }

        var lines = new List<string> { "- " + note };
        if (outcome is { P10TodayInr: { } poor, P50TodayInr: { } typical, P90TodayInr: { } good })
        {
            lines.Add($"- Poor / middle / good outcome when the horizon ends: {Format.Inr(outcome.P10Inr)} / {Format.Inr(outcome.P50Inr)} / {Format.Inr(outcome.P90Inr)}");
            lines.Add($"- The same in today's rupees: {Format.Inr(poor)} / {Format.Inr(typical)} / {Format.Inr(good)}");
        }

        return "\n\n# **Inflation (assumed)**\n" + string.Join("\n", lines);
    }

    private static string Percent(double value) => value.ToString("0.##", CultureInfo.InvariantCulture);

    /// <summary>The monthly-investing figures for an export: an AI report need not repeat them.</summary>
    private static string MonthlyText(GoalOutcome? outcome)
    {
        if (outcome is null || (outcome.MonthlySipInr is null && outcome.NeededForInr is null))
        {
            return "";
        }

        var lines = new List<string>();
        var stepped = outcome.StepUpPct is { } step ? $", stepped up {Percent(step)}% every 12 months" : "";
        if (outcome.MonthlySipInr is { } sip)
        {
            lines.Add($"- Simulated: {Format.Inr(sip)} a month, invested at the start of each month{stepped}");
            lines.Add($"- The amounts and chances here are {Before}");
            lines.Add($"- Money put in over {Format.Years(outcome.HorizonYears)}: {Format.Inr(outcome.InvestedInr)}");
            lines.Add($"- Poor / middle / good outcome: {Format.Inr(outcome.P10Inr)} / {Format.Inr(outcome.P50Inr)} / {Format.Inr(outcome.P90Inr)}");
            lines.Add($"- Chance of ending below what was put in: {Format.FractionPct(outcome.ProbabilityOfLoss)}");
            if (outcome.ProbabilityOfTarget is { } chance)
            {
                lines.Add($"- Chance of reaching the target: {outcome.Chance(chance)}");
            }
        }

        if (outcome is { NeededForInr: { } target, NeededMonthlyInr: { } half, NeededMonthlyLikelyInr: { } likely })
        {
            lines.Add(
                $"- Monthly amount that reached {Format.Inr(target)} in half of the simulations: {Format.Inr(half)}; "
                + $"in 8 of 10: {Format.Inr(likely)} (start of each month{stepped}; another run can differ by a point or two)" + PreTax(outcome));
        }

        return "\n\n# **Monthly investing (simulated)**\n" + string.Join("\n", lines);
    }

    public static string Verdict(OutOfSample result)
    {
        if (result.Benchmark is null)
        {
            return $"{result.Periods} yearly steps were tested; there was no benchmark to compare them with.";
        }

        var counted = $"beat its benchmark in {result.PeriodsBeatingBenchmark} of {result.Periods} years";
        return result.Periods < MinPeriodsForVerdict
            ? $"Only {result.Periods} yearly steps could be tested (it {counted}), so treat this as anecdotal."
            : $"The rule {counted}. With so few years, that is suggestive at best, and funds that closed or merged are missing, so it is still flattered.";
    }

    private static void OutOfSampleBlocks(List<Block> blocks, OutOfSample result, string benchmarkLabel)
    {
        blocks.Add(new Section(
            "Would this rule have worked? (out of sample)",
            $"Each year from {Format.Day(result.Start)} to {Format.Day(result.End)} the whole rule (screen, goal score, shortlist and weights) was run on only the history known that day, and the portfolio it chose was held for 12 months. Benchmark: {benchmarkLabel}."));
        var rows = new (string, Func<PortfolioStats, string>)[]
        {
            ("CAGR", s => Format.Pct(s.CagrPct)),
            ("Volatility", s => Format.Pct(s.VolatilityPct)),
            ("Max drawdown", s => Format.Pct(s.MaxDrawdownPct)),
            ("Total return", s => Format.Pct(s.TotalReturnPct)),
        };
        blocks.Add(Compare("Rule, chained", rows, result.Portfolio, result.Benchmark));
        blocks.Add(new Note(Verdict(result)));
    }

    public static string Verdict(ScreenValidation validation)
    {
        if (validation.Periods < MinPeriodsForVerdict)
        {
            var steps = validation.Periods == 1 ? "step" : "steps";
            return $"Only {validation.Periods} yearly {steps} could be tested, so treat this as anecdotal.";
        }

        var gap = validation.GoalRule.MeanExcessReturnPct - validation.SharpeRule.MeanExcessReturnPct;
        var direction = gap >= 0 ? "beat" : "trailed";
        return $"Over {validation.Periods} yearly steps the goal-aware ranking {direction} the plain Sharpe ranking by {Format.Num(Math.Abs(gap), 1)} points on average. With so few steps, that gap is suggestive at best.";
    }

    private static void Validation(List<Block> blocks, ScreenValidation validation)
    {
        blocks.Add(new Section(
            "Does the screen pick winners?",
            $"Each year the screen ranked {validation.AssetsPerPeriod} assets using only the year before, then the top {validation.TopGroupSize} per asset class were followed for the next 12 months."));
        blocks.Add(new Table(
            ["Ranking rule", "Excess return", "Beat average", "Rank corr.", "Fall vs average"],
            [.. new[] { validation.GoalRule, validation.SharpeRule }.Select(r => (IReadOnlyList<string>)
            [
                r.Label,
                Format.SignedPct(r.MeanExcessReturnPct, 2),
                Format.Pct(r.HitRatePct, 0),
                Format.Num(r.RankCorrelation),
                Format.SignedPct(r.DrawdownEdgePct),
            ])],
            new Dictionary<string, string>
            {
                ["Excess return"] = "Average return of the top group minus its asset-class average",
                ["Beat average"] = "Share of years the top group beat its asset-class average",
                ["Rank corr."] = "Rank correlation between score and next-year return",
                ["Fall vs average"] = "How much shallower the top group's worst fall in the next year was than its asset-class average, in points. Positive means it fell less.",
            }));
        blocks.Add(new Note(Verdict(validation)));
        if (validation.GoalRule.DrawdownEdgePct is { } edge)
        {
            var direction = edge >= 0 ? "shallower" : "deeper";
            blocks.Add(new Note(
                $"The goal-aware top group's worst fall in the following year was {Format.Num(Math.Abs(edge), 1)} points {direction} than its asset-class average: this rule exists to protect capital, so this matters as much as the return."));
        }
    }

    /// <summary>By instrument type and asset class, in first-seen order: a goal score only ranks
    /// within an asset class.</summary>
    private static List<(string Label, List<AssetMetrics> Items)> Groups(List<AssetMetrics> metrics) =>
        [.. metrics
            .GroupBy(m => (m.InstrumentType, m.AssetClass))
            .Select(g => (
                g.Key.AssetClass.Length > 0
                    ? $"{g.Key.InstrumentType} · {Format.AssetClass(g.Key.AssetClass)}"
                    : g.Key.InstrumentType,
                g.ToList()))];

    private static string Detail(AssetMetrics m)
    {
        if (m.GoalScore is null)
        {
            return $"Sharpe {m.Sharpe1Y} (1Y) · {m.Trend} trend · {Format.Pct(m.Return1yPct)} 1Y return";
        }

        var parts = new List<string> { $"Goal fit {Format.Num(m.GoalScore, 0)}/100" };
        if (m.CagrPct is not null)
        {
            parts.Add($"{Format.Pct(m.CagrPct)} CAGR (history)");
        }

        if (m.MaxDrawdownPct is not null)
        {
            parts.Add($"{Format.Pct(m.MaxDrawdownPct)} max drawdown (history)");
        }

        parts.Add($"Sharpe {m.Sharpe} (history)");
        return string.Join(" · ", parts);
    }

    private static void Screened(
        List<Block> blocks, SessionDetail session, IReadOnlyDictionary<string, List<PricePoint>>? history)
    {
        var metrics = session.AnalyzedMetrics;
        var groups = Groups(metrics);
        if (groups.Count > 0)
        {
            var byGoal = metrics.Any(m => m.GoalScore is not null);
            blocks.Add(new Section(
                "Highest-scoring in this screen",
                byGoal
                    ? "Ranked by how closely each matches the goal's measures, within its own asset class. A score is not a view on what to do with it."
                    : "Ranked by risk-adjusted return (Sharpe ratio)."));
            foreach (var (label, items) in groups)
            {
                blocks.Add(new Subheading(label));
                blocks.Add(new Bullets([.. items
                    .OrderByDescending(m => m.GoalScore ?? m.SharpeRatio)
                    .Take(TopPerGroup)
                    .Select((m, i) => $"{i + 1}. {m.Name}: {Detail(m)}")]));
            }
        }

        blocks.Add(new PriceSection(PriceChart(session, history)));

        if (metrics.Count > 0)
        {
            blocks.Add(new Section("Risk and return", "Volatility across, one-year return up."));
            blocks.Add(new ScatterChart(metrics));
        }

        foreach (var (label, items) in groups)
        {
            blocks.Add(new Section(label, $"Top selected {items.Count}. {HistoryNote}"));
            blocks.Add(new Table(
                ["Name", "Price", "Return (1Y)", "CAGR (history)", "Volatility (1Y)", "Max DD (history)", "Sharpe (history)", "Sortino (history)", "Alpha", "Goal Fit", "Trend", "P/E", "ROE"],
                [.. items.Select(m => (IReadOnlyList<string>)
                [
                    m.Name,
                    "₹" + Format.Num(m.LastPriceInr),
                    Format.Pct(m.Return1yPct, 2),
                    Format.Pct(m.CagrPct),
                    Format.Pct(m.VolatilityPct, 2),
                    Format.Pct(m.MaxDrawdownPct),
                    m.Sharpe,
                    m.Sortino,
                    Format.SignedPct(m.AlphaPct),
                    Format.Num(m.GoalScore, 0),
                    m.Trend,
                    m.PeRatio,
                    m.Roe,
                ])],
                new Dictionary<string, string>
                {
                    ["CAGR (history)"] = HistoryNote,
                    ["Max DD (history)"] = HistoryNote,
                    ["Sharpe (history)"] = AssetMetrics.FloorNote,
                    ["Sortino (history)"] = HistoryNote,
                    ["Alpha"] = "Annualised excess return over the benchmark",
                    ["Goal Fit"] = GoalFitHelp,
                }));
            if (items.Any(m => m.Sharpe == "n/a"))
            {
                blocks.Add(new Note(AssetMetrics.FloorNote));
            }
        }
    }

    /// <summary>What a person looks for first, before the long report.</summary>
    private static void AtAGlance(List<Block> blocks, SessionDetail session)
    {
        var cards = new List<(string, string, string)>();
        if (session.Backtest?.GoalOutcome is { } outcome)
        {
            // Where tax and costs were worked out, the first figures met are the ones after them.
            var after = outcome.AfterTax;
            var basis = after is null ? "before tax and costs" : "after tax and costs";
            if ((after is null ? outcome.ProbabilityOfTarget : after.ProbabilityOfTarget) is { } chance)
            {
                var written = outcome.Chance(chance);
                cards.Add((
                    "Chance of reaching the goal",
                    written,
                    // A number always says what it is of.
                    written == GoalOutcome.NoGrowthNeeded ? "the target is no more than the money put in"
                        : written == "0%" ? "no simulation reached it, " + basis + (outcome.TargetDescription.StartsWith("Earn ", StringComparison.Ordinal)
                            // A rate of return: paying in more does not raise it, nor need waiting longer.
                            ? ". The target return is above what the simulations reached"
                                + (outcome.TypicalYearlyPct() is { } typically ? $": typically {Format.Pct(typically)} a year before tax and costs" : "")
                            : ". Try a longer horizon or more each month under What if, below")
                        : "in the simulations, " + basis));
            }

            var typical = after?.Typical.AfterInr ?? outcome.P50Inr;
            cards.Add((
                "Typical outcome",
                typical is { } rupees ? Format.Inr(rupees) : Format.Num(outcome.P50Multiple) + "×",
                $"the median after {Format.Years(outcome.HorizonYears)}, {basis}"));
        }

        if (cards.Count > 0)
        {
            blocks.Add(new Cards(cards));
        }
    }

    /// <summary>The price chart's part of the screen; no prices yet while they are being fetched.</summary>
    public static IReadOnlyList<Block> PriceChart(
        SessionDetail session, IReadOnlyDictionary<string, List<PricePoint>>? history)
    {
        var names = session.AnalyzedMetrics.Select(m => (m.Ticker, m.Name))
            .Concat(session.Portfolio.Select(p => (p.Ticker, p.Name)))
            .DistinctBy(n => n.Ticker)
            .ToDictionary(n => n.Ticker, n => n.Name);
        var title = new Section(
            session.Portfolio.Count > 0 ? "Largest holdings (normalised)" : "Comparative performance (normalised)",
            "Growth of ₹100 invested at the start of the period.");
        if (history is null || history.Count == 0)
        {
            return [title, new Note(history is null ? LoadingPrices : NoPrices)];
        }

        return
        [
            title,
            new LineChart(
                "Price history of the largest holdings",
                [.. history.Select(h => (names.GetValueOrDefault(h.Key, h.Key), (IReadOnlyList<PricePoint>)h.Value))]),
        ];
    }
}

namespace AIFRS.Core.Tests;

public class ResultsTests
{
    private static readonly Dictionary<string, List<PricePoint>> NoHistory = [];

    private static SessionDetail Sample() => new()
    {
        FinalThesis = "# **Summary**\nText.",
        ReportSource = "",
        AnalyzedMetrics =
        [
            new() { Ticker = "A", Name = "Alpha Ltd", InstrumentType = "Stocks", SharpeRatio = 1.2, Trend = "Bullish", Return1yPct = 5 },
        ],
        Portfolio = [new() { Ticker = "A", Name = "Alpha Ltd", AssetClass = "equity", WeightPct = 100 }],
        Backtest = new()
        {
            Rebalance = "Yearly",
            BenchmarkLabel = "Nifty 50",
            Curve = [new("2026-01-01", 100, null)],
            CalendarYears = [new(2025, 1, null)],
            GoalOutcome = new() { ProbabilityOfTarget = 0.5, HistoryReturnPct = 20, AssumedReturnPct = 12, TargetInr = 2, StartValueInr = 1, P10Inr = 1 },
            OutOfSample = new() { Periods = 2 },
            ScreenValidation = new() { Periods = 1 },
        },
    };

    [Fact]
    public void Missing_parts_are_left_out_and_the_disclaimer_is_not()
    {
        var bare = Results.Build(new SessionDetail(), NoHistory);
        var report = Assert.IsType<Report>(bare[2]);

        Assert.Contains(report.Lines, l => l.Text == Legal.DisclaimerWithoutAi);
        Assert.Equal(Legal.DisclaimerWithoutAi, Assert.IsType<Note>(bare[^1]).Text);
        Assert.DoesNotContain(bare, b => b is Table or LineChart or ScatterChart or Allocation);
        Assert.EndsWith(Legal.DisclaimerWithoutAi, Results.Export(new SessionDetail()).TrimEnd());
    }

    [Fact]
    public void A_backtest_without_benchmark_or_amounts_has_narrower_tables()
    {
        var blocks = Results.Build(Sample(), NoHistory);
        var tables = blocks.OfType<Table>().ToList();

        var held = Assert.Single(blocks.OfType<SuggestedTable>());
        Assert.Null(held.Amount);
        Assert.Null(held.Monthly);
        Assert.Equal(["Measure", "Portfolio"], tables[0].Headers);
        Assert.Equal("2025*", tables[1].Rows[0][0]);
        Assert.Single(blocks.OfType<LineChart>().Single().Series);
        Assert.Contains(blocks, b => b is Note { Text: var t } && t.Contains("Without AI", StringComparison.OrdinalIgnoreCase));
    }

    [Fact]
    public void Overlap_is_shown_and_saved_with_unknown_funds_never_as_none()
    {
        var session = Sample() with
        {
            FinalThesis = Legal.WithDisclaimer("Commentary."),
            Overlap = new()
            {
                Funds =
                [
                    new() { Name = "Known Fund", AsOf = "2026-11-30", Old = true },
                    new() { Name = "Other Fund", AsOf = "2026-11-30" },
                    new() { Name = "Unread Fund", UnknownBecause = "Not covered." },
                ],
                Pairs =
                [
                    new() { First = "Known Fund", Second = "Other Fund", OverlapPct = 14, LargestShared = [new() { Name = "Infosys", SmallerPct = 5 }] },
                    new() { First = "Known Fund", Second = "Unread Fund" },
                    new() { First = "Other Fund", Second = "Third Fund", OverlapPct = 0 },
                ],
                LargestStocks = [new() { Name = "Infosys", PortfolioPct = 11.25, ThroughFundsPct = 1.25, HeldDirectlyPct = 10 }],
                UnknownPct = 25,
                Notes = ["A note."],
            },
        };

        var blocks = Results.Build(session, NoHistory);
        var cells = blocks.OfType<Table>().SelectMany(t => t.Rows).SelectMany(r => r).ToList();

        Assert.Contains("As on 30 Nov 2026 (out of date)", cells);
        Assert.Contains("Unknown. Not covered.", cells);
        Assert.Contains("Infosys 5.0%", cells);
        Assert.Contains("Unknown", cells);
        Assert.Contains("None", cells);
        Assert.Contains("11.25%", cells);
        const string unknown = "Equity funds making up 25.0% of the portfolio have unknown holdings";
        Assert.Contains(blocks, b => b is Warning { Text: var t } && t.StartsWith(unknown, StringComparison.Ordinal));
        Assert.Contains(blocks, b => b is Note { Text: "A note." });
        var text = Results.Export(session);
        Assert.Contains("- Known Fund and Other Fund: overlap 14.0% (Infosys 5.0%)", text, StringComparison.Ordinal);
        Assert.Contains("- Known Fund and Unread Fund: overlap Unknown", text, StringComparison.Ordinal);
        Assert.Contains("- Infosys: 11.25% of the portfolio", text, StringComparison.Ordinal);
        Assert.Contains(unknown, text, StringComparison.Ordinal);
        Assert.Contains("Largest companies across funds and direct shares:", text, StringComparison.Ordinal);
        Assert.EndsWith(Legal.DisclaimerWithoutAi, text.TrimEnd());

        var bare = Results.Build(session with { Overlap = new() }, NoHistory);
        Assert.Contains(bare, b => b is Section { Text: "Fund overlap" });
        Assert.DoesNotContain(bare, b => b is Subheading { Text: var t } && t.StartsWith("Largest companies", StringComparison.Ordinal));
    }

    [Fact]
    public void Export_keeps_the_disclaimer_last()
    {
        var session = Sample() with { FinalThesis = Legal.WithDisclaimer("Commentary.") };
        session.Portfolio[0] = session.Portfolio[0] with { AmountInr = 900000 };

        var text = Results.Export(session);

        Assert.EndsWith(Legal.DisclaimerWithoutAi, text.TrimEnd());
        Assert.Contains("- Alpha Ltd (A): 100.0%, ₹9,00,000", text, StringComparison.Ordinal);
        Assert.Equal(text.IndexOf(Legal.DisclaimerWithoutAi, StringComparison.Ordinal), text.LastIndexOf(Legal.DisclaimerWithoutAi, StringComparison.Ordinal));
    }

    [Fact]
    public void Money_not_invested_is_listed_last_and_said_to_earn_nothing()
    {
        var session = Sample() with
        {
            FinalThesis = Legal.WithDisclaimer("Commentary."),
            GoalAssessment = new()
            {
                GoalLabel = "Wealth creation",
                HorizonYears = 12,
                TargetMix = new() { ["equity"] = 75, ["gold"] = 10, ["cash"] = 15 },
                IdealMix = new() { ["equity"] = 75, ["debt"] = 15, ["gold"] = 10 },
            },
        };
        session.Portfolio[0] = session.Portfolio[0] with { WeightPct = 85, AmountInr = 85000 };
        session.Portfolio.Add(new()
        {
            Ticker = "CASH",
            Name = "Cash, earning nothing",
            InstrumentType = "Cash",
            AssetClass = "cash",
            WeightPct = 15,
            AmountInr = 15000,
        });

        var blocks = Results.Build(session, NoHistory);
        var table = Assert.Single(blocks.OfType<SuggestedTable>());
        var cash = table.Classes[^1];

        Assert.Equal("Not invested", cash.Name);
        Assert.Equal("earns 0%", Assert.Single(cash.Holdings).Detail);
        Assert.Contains(blocks.OfType<Facts>().SelectMany(f => f.Items), i => i == ("Not invested", "15% (ideal 0%)"));
        Assert.Contains("- Cash, earning nothing (earns 0%): 15.0%, ₹15,000", Results.Export(session), StringComparison.Ordinal);

        var moved = Results.WhatIf(new() { Mix = new() { ["cash"] = 15, ["gold"] = 10, ["equity"] = 75 } });
        Assert.Equal(
            [("Equity", "75%"), ("Gold", "10%"), ("Not invested", "15%")],
            moved.OfType<Facts>().Single().Items);
    }

    [Theory]
    [InlineData(2, false, "there was no benchmark")]
    [InlineData(2, true, "anecdotal")]
    [InlineData(5, true, "suggestive at best")]
    public void The_out_of_sample_verdict_is_modest(int periods, bool benchmark, string expected) =>
        Assert.Contains(expected, Results.Verdict(new OutOfSample { Periods = periods, Benchmark = benchmark ? new() : null }), StringComparison.Ordinal);

    [Theory]
    [InlineData(1, 0, "1 yearly step could")]
    [InlineData(2, 0, "2 yearly steps could")]
    [InlineData(5, 2, "beat the plain")]
    [InlineData(5, -2, "trailed the plain")]
    public void The_screen_verdict_is_modest(int periods, double gap, string expected) =>
        Assert.Contains(expected, Results.Verdict(new ScreenValidation { Periods = periods, GoalRule = new() { MeanExcessReturnPct = gap } }), StringComparison.Ordinal);
}

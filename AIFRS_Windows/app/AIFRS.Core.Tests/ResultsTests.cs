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

        Assert.Contains(report.Lines, l => l.Text == Legal.Disclaimer);
        Assert.Equal(Legal.Disclaimer, Assert.IsType<Note>(bare[^1]).Text);
        Assert.DoesNotContain(bare, b => b is Table or LineChart or ScatterChart or Allocation);
        Assert.EndsWith(Legal.Disclaimer, Results.Export(new SessionDetail()).TrimEnd());
    }

    [Fact]
    public void A_backtest_without_benchmark_or_amounts_has_narrower_tables()
    {
        var blocks = Results.Build(Sample(), NoHistory);
        var tables = blocks.OfType<Table>().ToList();

        Assert.Equal(["Holding", "Class", "Weight", "Goal fit"], tables[0].Headers);
        Assert.Equal(["Measure", "Portfolio"], tables[1].Headers);
        Assert.Equal("2025*", tables[2].Rows[0][0]);
        Assert.Single(blocks.OfType<LineChart>().Single().Series);
        Assert.Contains(blocks, b => b is Note { Text: var t } && t.Contains("Without AI", StringComparison.OrdinalIgnoreCase));
    }

    [Fact]
    public void Export_keeps_the_disclaimer_last()
    {
        var session = Sample() with { FinalThesis = Legal.WithDisclaimer("Commentary.") };
        session.Portfolio[0] = session.Portfolio[0] with { AmountInr = 900000 };

        var text = Results.Export(session);

        Assert.EndsWith(Legal.Disclaimer, text.TrimEnd());
        Assert.Contains("Alpha Ltd (A), Equity: 100.0%, ₹9,00,000", text, StringComparison.Ordinal);
        Assert.Equal(text.IndexOf(Legal.Disclaimer, StringComparison.Ordinal), text.LastIndexOf(Legal.Disclaimer, StringComparison.Ordinal));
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

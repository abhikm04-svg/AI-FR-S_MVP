using System.Diagnostics;

namespace AIFRS.Core.Tests;

/// <summary>Writes the invented statements with the backend's own test writer.</summary>
public sealed class Statements : IDisposable
{
    public const string Password = "ABCDE1234F";

    public string Folder { get; } = Directory.CreateTempSubdirectory("aifrs-cas-").FullName;

    public Statements()
    {
        var writer = Path.Combine(
            Path.GetDirectoryName(TestBackend.Path)!, "examples", OperatingSystem.IsWindows() ? "statements.exe" : "statements");
        using var process = Process.Start(writer, [Folder]);
        process.WaitForExit();
        Assert.Equal(0, process.ExitCode);
    }

    public string this[string name] => Path.Combine(Folder, name);

    public void Dispose() => Directory.Delete(Folder, recursive: true);
}

public sealed class PortfolioTests(Engine engine, Statements statements)
    : IClassFixture<Engine>, IClassFixture<Statements>
{
    private const string Fund = "INF000TEST01";
    private const string DebtFund = "INF000TEST02";
    private const string Share = "INE000TEST01";

    [Fact]
    public async Task A_statement_is_checked_kept_described_and_deleted()
    {
        var api = engine.Api;
        await api.ChangeSettings("");
        Assert.Empty((await api.Portfolio()).Holdings);

        var wrong = await Assert.ThrowsAsync<ApiException>(() => api.ReadStatement(statements["detailed.pdf"], "no"));
        Assert.Contains("password does not open", wrong.Message, StringComparison.Ordinal);

        var review = new StatementReview(await api.ReadStatement(statements["detailed.pdf"], Statements.Password));
        Assert.Equal(2, review.Holdings.Count);
        Assert.Empty(review.Unmatched);
        Assert.Contains("add up to ₹80,700; the statement says ₹81,000. They differ", review.Totals, StringComparison.Ordinal);

        // Names come from AMFI's list; what was printed is shown only while checking.
        Assert.All(review.Holdings, h => Assert.False(h.Unnamed));
        Assert.All(review.Holdings, h => Assert.NotNull(h.ReadAs));

        var held = await api.ImportStatement(review.Corrected);
        Assert.All(held.Holdings, h => Assert.Null(h.ReadAs));
        Assert.Equal((2, "2025-12-31"), (held.Holdings.Count, held.AsOf));

        var report = await api.HoldingsReport();
        var blocks = Portfolios.Build(report);
        Assert.Contains(blocks, b => b is Note { Text: var t } && t == Legal.Disclaimer);
        var table = blocks.OfType<Table>().First();
        Assert.Equal(2, table.Rows.Count);
        Assert.NotNull(report.Backtest);
        Assert.Contains(blocks, b => b is Section { Text: "Backtest of today's mix" });
        Assert.Contains(report.Holdings, h => h.Record is not null);

        // The value can become a check-in of a saved plan.
        var (date, value, invested) = Portfolios.CheckIn(report, new DateOnly(2027, 1, 31));
        Assert.Equal(("2027-01-31", Math.Round(report.TotalValue).ToString("0", System.Globalization.CultureInfo.InvariantCulture)), (date, value));
        Assert.Equal("63350", invested);
        Assert.NotNull(Plans.Entry(date, value, invested).Entry);
        Assert.Equal("", Portfolios.CheckIn(new HoldingsReport(), new DateOnly(2027, 1, 31)).Invested);

        // What was paid, typed in and cleared again.
        var paid = Portfolios.WithCost(held, Fund, "30,000")!;
        held = await api.CorrectPortfolio(paid);
        Assert.Equal(30000, held.Holdings.Single(h => h.Isin == Fund).TypedCost);
        Assert.Equal("typed", (await api.HoldingsReport()).Holdings.Single(h => h.Isin == Fund).Gain.CostFrom);
        Assert.Null(Portfolios.WithCost(held, Fund, "lots"));
        held = await api.CorrectPortfolio(Portfolios.WithCost(held, Fund, " ")!);
        Assert.Null(held.Holdings.Single(h => h.Isin == Fund).TypedCost);

        var form = new ProfileForm { GoalType = "retirement", TargetAmount = "2,00,000", MonthlySip = "2000" };
        var goal = await api.HoldingsGoal([Fund, DebtFund], form.Request());
        var goalBlocks = Portfolios.Build(goal);
        Assert.Contains(goalBlocks, b => b is Note { Text: var t } && t == Legal.Disclaimer);
        Assert.Contains(goalBlocks, b => b is Table { Headers: ["Asset class", "Chosen holdings", ..] });
        Assert.NotNull(goal.GoalOutcome?.ProbabilityOfTarget);
        Assert.Contains(goalBlocks, b => b is Section { Text: "Will it reach your goal?" });
        await Assert.ThrowsAsync<ApiException>(() => api.HoldingsGoal([], form.Request()));

        // The AI gets the shown text only, after agreement.
        var preview = await api.AiPreview();
        Assert.DoesNotContain("ZZNAME", preview.Request, StringComparison.Ordinal);
        Assert.DoesNotContain("Invented", preview.Request, StringComparison.Ordinal);
        Assert.Contains("Beta Flexi Cap Fund", preview.Request, StringComparison.Ordinal);
        var refused = await Assert.ThrowsAsync<ApiException>(() => api.AiCommentary(preview.Id));
        Assert.Contains("Connect an AI provider", refused.Message, StringComparison.Ordinal);

        await api.DeletePortfolio();
        Assert.Empty((await api.Portfolio()).Holdings);
    }

    [Fact]
    public async Task What_was_read_can_be_corrected_before_it_is_kept()
    {
        var api = engine.Api;
        var review = new StatementReview(await api.ReadStatement(statements["cdsl.pdf"], Statements.Password));
        Assert.Single(review.Unmatched);
        Assert.EndsWith("They agree.", review.Totals, StringComparison.Ordinal);

        Assert.Equal("Enter the number of units or shares.", review.SetUnits(Share, "many"));
        Assert.Null(review.SetUnits(Share, "40"));
        Assert.Equal(20000, review.Holdings.Single().Value);
        Assert.Null(review.SetUnits(Share, "41"));
        Assert.Equal(20500, review.Holdings.Single().Value);
        Assert.Contains("They differ", review.Totals, StringComparison.Ordinal);

        Assert.StartsWith("An ISIN is 12", review.Add("abc", "A fund", "1"), StringComparison.Ordinal);
        Assert.Equal("That ISIN is already listed.", review.Add(Share.ToLowerInvariant(), "Again", "1"));
        Assert.Equal("Enter a name and the number of units or shares.", review.Add(Fund, " ", "1"));
        Assert.Equal("Enter a name and the number of units or shares.", review.Add(Fund, "A fund", "0"));
        Assert.Null(review.Add($" {Fund.ToLowerInvariant()} ", "A fund", "10"));
        Assert.Contains("(1 without a value)", review.Totals, StringComparison.Ordinal);
        review.Remove(Fund);
        Assert.Single(review.Corrected.Holdings);

        var unlisted = new StatementReview(new Statement
        {
            Holdings = [new Holding { Isin = Fund, Name = "Unnamed holding " + Fund, ReadAs = "As printed" }],
        });
        Assert.True(unlisted.Holdings[0].Unnamed);
        unlisted.SetName(Fund, "  ");
        Assert.True(unlisted.Holdings[0].Unnamed);
        unlisted.SetName(Share, "Ignored");
        unlisted.SetName(Fund, new string('x', 250));
        Assert.Equal(200, unlisted.Holdings[0].Name.Length);
        unlisted.SetName(Fund, " My fund ");
        Assert.Equal(("My fund", false), (unlisted.Holdings[0].Name, unlisted.Holdings[0].Unnamed));

        var none = new StatementReview(new Statement());
        Assert.EndsWith("The statement's own total was not found.", none.Totals, StringComparison.Ordinal);
    }

    [Fact]
    public void A_report_says_what_is_missing()
    {
        var holding = new HoldingReport
        {
            Isin = Fund,
            Name = "A fund",
            AssetClass = "equity",
            ValueFromStatement = true,
            Checks = ["Check this."],
            Gain = new Gain(null, null, null, null, "No history."),
        };
        var report = new HoldingsReport
        {
            Holdings = [holding, holding with { Name = "Another", Value = 5, ValueDate = null }],
            Backtest = new HeldBacktest { BenchmarkLabel = "Nifty", Excluded = [new("A fund", 12.5)] },
            Notes = ["A note."],
        };
        var blocks = Portfolios.Build(report);
        var bullets = blocks.OfType<Bullets>().SelectMany(b => b.Items).ToList();
        Assert.Contains("Check this.", bullets);
        Assert.Contains("No history.", bullets);
        Assert.Contains("No value is known.", bullets);
        Assert.Contains("The value is the statement's own, of its date.", bullets);
        Assert.Contains(blocks, b => b is Warning { Text: var t } && t.Contains("A fund (12.5%", StringComparison.Ordinal));
        var goal = Portfolios.Build(new HoldingsGoal { Excluded = [new("A fund", 1)], Notes = ["A note."] });
        Assert.Contains(goal, b => b is Warning);
        Assert.Equal(Legal.Disclaimer, Assert.IsType<Note>(goal[^1]).Text);

        var commentary = Portfolios.Build(new AiCommentary("It holds two funds.", "Claude x"));
        var text = string.Join("\n", commentary.OfType<Report>().SelectMany(r => r.Lines).Select(l => l.ToString()));
        Assert.Contains("not registered with SEBI", text, StringComparison.Ordinal);
    }
}

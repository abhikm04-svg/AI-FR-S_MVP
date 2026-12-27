namespace AIFRS.Core.Tests;

public class LogicTests
{
    [Fact]
    public void Numbers_are_shown_as_the_web_app_shows_them()
    {
        Assert.Equal("—", Format.Pct(null));
        Assert.Equal("—", Format.Num(double.NaN));
        Assert.Equal("+1.2%", Format.SignedPct(1.2));
        Assert.Equal("-3.4%", Format.SignedPct(-3.4));
        Assert.Equal("₹1,23,45,678", Format.Inr(12345678));
        Assert.Equal("—", Format.Inr(null));
        Assert.Equal("63%", Format.FractionPct(0.625));
        Assert.Equal("—", Format.FractionPct(null));
        Assert.Equal(["Equity", "Debt", "Gold", "other"], new[] { "equity", "debt", "gold", "other" }.Select(Format.AssetClass));
        Assert.Equal("1 year", Format.Years(1));
        Assert.Equal("2.5 years", Format.Years(2.5));
        var now = DateTimeOffset.UtcNow;
        Assert.Equal(["just now", "5m ago", "3h ago", "2d ago"], new[] { 0, 5, 200, 3000 }.Select(m => Format.Ago(now.AddMinutes(-m), now)));
    }

    [Fact]
    public void The_form_keeps_the_backends_limits()
    {
        var form = new ProfileForm();
        Assert.Empty(form.Errors());
        Assert.NotEmpty(form.GoalHint);
        var request = form.Request();
        Assert.Equal("Moderate", request.Risk);
        // Gold is chosen unless it is unticked.
        Assert.Contains("Gold/Commodities", request.Instruments);
        Assert.Null(request.Capital);

        form.Toggle("Stocks", false);
        form.Toggle("Mutual Funds/ETFs", false);
        form.Toggle("Gold/Commodities", false);
        form.RiskIsRange = true;
        form.RiskFrom = "Aggressive";
        form.Horizon = "51";
        form.Capital = "-1";
        form.TargetAmount = "2000000000000";

        Assert.Equal(
            [
                "Select at least one investment type.",
                "The range must run from the lower risk level to the higher one.",
                "Enter a horizon between 0.5 and 50 years.",
                "Capital: enter an amount greater than zero, or leave it blank.",
                "Target amount: that amount is too large (maximum ₹10,00,00,00,00,000).",
            ],
            form.Errors());
        Assert.Equal(["Instrument-Stocks", "RiskTo", "Horizon", "Capital", "TargetAmount"], form.Problems().Select(p => p.Field));
        Assert.Equal("30+", ProfileForm.ReturnOptions[^1]);
    }

    [Fact]
    public void Cards_follow_the_run()
    {
        static StepState[] States(string session, string? node, string? failed = null) =>
            [.. Agents.States(new Progress(session, node, failed, null))];
        const StepState p = StepState.Pending, a = StepState.Active, d = StepState.Done, e = StepState.Error;

        Assert.Equal([p, p, p, p], Agents.States(null));
        Assert.Equal([a, p, p, p], States("running", null));
        Assert.Equal([d, d, a, p], States("running", "backtesting"));
        Assert.Equal([d, e, p, p], States("failed", "error", "analyst"));
        Assert.Equal([p, p, p, p], States("failed", null));
        Assert.Equal([d, d, d, d], States("running", "done"));
    }

    [Fact]
    public void Markdown_is_split_into_lines_and_bold_runs()
    {
        var lines = Markdown.Parse("## Title\n\n- a **b** c\n> quote\n---\n2 ** 3");

        Assert.Equal(
            [LineKind.Heading, LineKind.Bullet, LineKind.Quote, LineKind.Rule, LineKind.Paragraph],
            lines.Select(l => l.Kind));
        Assert.Equal([new Span("a ", false), new Span("b", true), new Span(" c", false)], lines[1].Spans);
        Assert.Equal("2 ** 3", lines[4].Text);
    }

    [Fact]
    public void Charts_fit_their_box()
    {
        var chart = Charts.Lines(
            [("one", [new("2026-01-01", 100), new("2026-01-03", 200)]), ("empty", [])], 100, 50);
        Assert.Equal("one", Assert.Single(chart.Lines).Name);
        Assert.All(chart.Lines[0].Points, q => Assert.True(q.X is >= 0 and <= 100 && q.Y is >= 0 and <= 50));
        Assert.Equal(5, chart.Y.Count);
        Assert.Equal(["2026-01-01", "2026-01-02", "2026-01-03"], chart.X.Select(t => t.Label));
        Assert.Empty(Charts.Lines([], 100, 50).Lines);
        Assert.Equal(50, Charts.Lines([("flat", [new("2026-01-01", 7)])], 100, 50).Lines[0].Points[0].X);

        var scatter = Charts.Scatter([new() { Name = "A", VolatilityPct = 10, Return1yPct = -5, SharpeRatio = 9 }], 100, 100);
        var dot = Assert.Single(scatter.Dots);
        Assert.Equal(10, dot.Radius);
        Assert.Contains("-5.0%", dot.Label, StringComparison.Ordinal);
        Assert.Empty(Charts.Scatter([], 1, 1).Dots);
    }

    [Fact]
    public void A_changed_disclaimer_must_be_acknowledged_again()
    {
        var folder = Directory.CreateTempSubdirectory("aifrs-ack-").FullName;
        var first = new Acknowledgement(folder, "one");
        Assert.False(first.IsGiven);
        first.Give();
        Assert.True(new Acknowledgement(folder, "one").IsGiven);
        Assert.False(new Acknowledgement(folder, "two").IsGiven);
        Assert.False(new Acknowledgement(folder).IsGiven);
    }

    [Fact]
    public void The_user_id_is_kept_and_a_spoilt_one_replaced()
    {
        var folder = Directory.CreateTempSubdirectory("aifrs-id-").FullName;
        var id = AppData.UserId(folder);
        Assert.Equal(id, AppData.UserId(folder));
        File.WriteAllText(Path.Combine(folder, "user-id.txt"), "rubbish");
        Assert.NotEqual(id, AppData.UserId(folder));
        Assert.EndsWith(Environment.ProcessId.ToString(System.Globalization.CultureInfo.InvariantCulture), AppData.Folder(), StringComparison.Ordinal);
    }

    [Fact]
    public void Paid_providers_are_warned_about()
    {
        Assert.Equal("openrouter", ProviderChoice.All[0].Id);
        Assert.All(ProviderChoice.All, c => Assert.True(c.MayCharge));
        Assert.Contains("may charge you", ProviderChoice.ChargeWarning("Claude"), StringComparison.Ordinal);
    }

    [Fact]
    public void The_disclaimer_says_what_it_must()
    {
        foreach (var part in new[] { "an AI-generated overview", "not investment advice", "not registered with SEBI", "past performance", "market risks", "SEBI-registered investment adviser" })
        {
            Assert.Contains(part, Legal.Disclaimer, StringComparison.Ordinal);
        }

        Assert.Contains("Not investment advice", Legal.ShortNotice, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("Recommended portfolio")]
    [InlineData("Model portfolio")]
    [InlineData("Top Recommendations")]
    [InlineData("Client Profile")]
    [InlineData("Senior Investment Strategist")]
    public void The_app_never_uses_an_advisers_words(string phrase)
    {
        var root = new DirectoryInfo(AppContext.BaseDirectory);
        while (!File.Exists(Path.Combine(root!.FullName, "legal", "DISCLAIMER.txt")))
        {
            root = root.Parent;
        }

        var sources = new[] { "app", Path.Combine("backend", "src") }
            .SelectMany(part => Directory.EnumerateFiles(Path.Combine(root.FullName, part), "*", SearchOption.AllDirectories))
            .Where(f => f.EndsWith(".cs", StringComparison.Ordinal) || f.EndsWith(".rs", StringComparison.Ordinal) || f.EndsWith(".xaml", StringComparison.Ordinal))
            .Where(f => !f.Split(Path.DirectorySeparatorChar).Any(d => d is "bin" or "obj" or "AIFRS.Core.Tests" or "AIFRS.UITests"))
            .ToList();

        Assert.NotEmpty(sources);
        Assert.DoesNotContain(sources, f => File.ReadAllText(f).Contains(phrase, StringComparison.OrdinalIgnoreCase));
    }
}

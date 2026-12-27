namespace AIFRS.Core.Tests;

public sealed class ApiClientTests(Engine engine) : IClassFixture<Engine>
{
    private ApiClient Api => engine.Api;

    private async Task<(string Id, List<Progress> Progress)> Run(ProfileForm form)
    {
        var id = await Api.CreateSession(form.Request());
        await Api.Run(id);
        var seen = new List<Progress>();
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(120));
        await foreach (var item in Api.Watch(id, limit.Token))
        {
            seen.Add(item);
        }

        return (id, seen);
    }

    [Fact]
    public async Task A_run_without_AI_gives_every_section_and_the_disclaimer()
    {
        await Api.ChangeSettings("");
        var form = new ProfileForm { Capital = "900000", TargetAmount = "2000000", Horizon = "10" };
        form.Toggle("Gold/Commodities", true);

        var (id, progress) = await Run(form);
        var session = await Api.Session(id);
        var history = await Api.PriceHistory(id);
        var blocks = Results.Build(session, history);

        Assert.Equal("completed", progress[^1].SessionStatus);
        Assert.All(Agents.States(progress[^1]), s => Assert.Equal(StepState.Done, s));
        Assert.Equal("completed", session.Status);
        Assert.NotEmpty(session.AnalyzedMetrics);
        Assert.NotEmpty(session.Portfolio);
        Assert.NotNull(session.GoalAssessment);
        Assert.NotNull(session.Backtest!.GoalOutcome);
        Assert.NotEmpty(history);
        Assert.EndsWith(Legal.DisclaimerWithoutAi, session.FinalThesis.TrimEnd());
        Assert.EndsWith(Legal.DisclaimerWithoutAi, Results.Export(session).TrimEnd());
        Assert.Contains(blocks, b => b is Note { Text: var t } && t == Legal.DisclaimerWithoutAi);
        Assert.Contains(blocks, b => b is Section { Text: "Illustrative portfolio" });
        Assert.Contains(blocks, b => b is Section { Text: "Highest-scoring in this screen" });
        Assert.Contains(blocks, b => b is LineChart);
        Assert.Contains(blocks, b => b is ScatterChart);
        Assert.Contains(await Api.Sessions(), s => s.Id == id && s.Status == "completed");
    }

    [Fact]
    public async Task A_monthly_investment_reaches_the_engine_and_comes_back()
    {
        await Api.ChangeSettings("");
        var (id, _) = await Run(new ProfileForm { MonthlySip = "10000", StepUp = "5", TargetAmount = "3000000" });
        var outcome = (await Api.Session(id)).Backtest!.GoalOutcome!;

        Assert.Equal((10000d, 5d), (outcome.MonthlySipInr, outcome.StepUpPct));
        Assert.Equal(3000000, outcome.NeededForInr);
        Assert.True(outcome.InvestedInr > 0);
        Assert.True(outcome.NeededMonthlyLikelyInr >= outcome.NeededMonthlyInr);
    }

    [Fact]
    public async Task A_target_in_todays_rupees_reaches_the_engine_and_comes_back()
    {
        await Api.ChangeSettings("");
        var (id, _) = await Run(new ProfileForm { Capital = "900000", TargetAmount = "2000000", TargetInTodaysMoney = true });
        var outcome = (await Api.Session(id)).Backtest!.GoalOutcome!;

        Assert.Equal((4d, true), (outcome.InflationPct, outcome.TargetInTodaysMoney));
        Assert.Equal(2000000, outcome.TargetTodayInr!.Value, 1);
        Assert.Equal(2000000 * Math.Pow(1.04, 10), outcome.TargetInr!.Value, 1);
        Assert.True(outcome.P50TodayInr < outcome.P50Inr);
        Assert.True(outcome.P10TodayInr <= outcome.P90TodayInr);
    }

    [Fact]
    public async Task A_connected_provider_writes_the_commentary_and_the_disclaimer_stays()
    {
        var settings = await Api.ChangeSettings("gemini", new ProviderUpdate("gemini", Key: "test-key-123"));
        Assert.Equal("gemini", settings.Provider);
        Assert.True(settings.Providers.Single(p => p.Id == "gemini").Ready);
        Assert.True((await Api.TestProvider("gemini")).Ok);
        Assert.NotEmpty(await Api.Models("gemini"));

        var (id, _) = await Run(new ProfileForm { RiskIsRange = true });
        var session = await Api.Session(id);

        Assert.NotEmpty(session.ReportSource);
        Assert.Contains("The target mix fits the goal.", session.FinalThesis, StringComparison.Ordinal);
        Assert.EndsWith(Legal.Disclaimer, session.FinalThesis.TrimEnd());
    }

    [Fact]
    public async Task What_the_backend_turns_down_is_reported_in_its_words()
    {
        var missing = await Assert.ThrowsAsync<ApiException>(() => Api.Session("no-such-run"));
        Assert.NotEmpty(missing.Message);
        await Assert.ThrowsAsync<ApiException>(async () =>
        {
            await foreach (var _ in Api.Watch("no-such-run"))
            {
            }
        });
        var bad = await Assert.ThrowsAsync<ApiException>(
            () => Api.ChangeSettings(null, new ProviderUpdate("custom", BaseUrl: "http://example.com")));
        Assert.NotEmpty(bad.Message);
    }

    [Fact]
    public async Task OpenRouter_sign_in_and_data_refresh_can_be_started()
    {
        var url = await Api.ConnectOpenRouter();
        Assert.StartsWith("http", url, StringComparison.Ordinal);
        Assert.Equal("waiting", (await Api.ConnectStatus()).State);
        await Api.StartIngestion();
        Assert.True((await Api.Ingestion()).Schemes > 0);
    }

    [Fact]
    public async Task A_backend_that_is_gone_is_said_plainly()
    {
        using var http = new HttpClient { BaseAddress = new Uri("http://127.0.0.1:9/") };
        var error = await Assert.ThrowsAsync<ApiException>(() => new ApiClient(http, "someone-1").Sessions());
        Assert.StartsWith("The analysis engine did not answer.", error.Message, StringComparison.Ordinal);
    }
}

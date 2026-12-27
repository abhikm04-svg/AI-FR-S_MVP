using System.Net;
using System.Text;

namespace AIFRS.Core.Tests;

public sealed class GapTests
{
    private static readonly TimeSpan Every = TimeSpan.FromMilliseconds(5);
    private static readonly TimeSpan Limit = TimeSpan.FromSeconds(30);

    private sealed class Stub(Func<string, HttpResponseMessage> answer) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancel) =>
            Task.FromResult(answer(request.RequestUri!.AbsolutePath));
    }

    private static HttpResponseMessage Ok(string body) =>
        new(HttpStatusCode.OK) { Content = new StringContent(body, Encoding.UTF8, "application/json") };

    private static ApiClient Client(Func<string, HttpResponseMessage> answer) =>
        new(new HttpClient(new Stub(answer)) { BaseAddress = new Uri("http://127.0.0.1:9/") }, "someone-1");

    private static async Task<List<Progress>> Follow(Func<ApiClient> api, TimeSpan? limit = null)
    {
        var seen = new List<Progress>();
        await foreach (var item in Follower.Follow(api, "run", Every, limit ?? Limit))
        {
            seen.Add(item);
        }

        return seen;
    }

    private const string Started = "data: {\"session_status\":\"running\",\"node_status\":\"analyzing\"}\n\n";

    [Fact]
    public async Task A_stream_that_ends_early_is_followed_up_by_asking()
    {
        var asked = 0;
        var before = Client(path => Ok(Started));
        // The engine that comes back has marked the run it lost as failed.
        var after = Client(path => ++asked < 3
            ? Ok("{\"status\":\"running\"}")
            : Ok("{\"status\":\"failed\",\"error_message\":\"Interrupted.\"}"));
        var calls = 0;

        var seen = await Follow(() => ++calls switch
        {
            1 => before,
            2 => throw new ApiException("not ready"),
            _ => after,
        });

        Assert.Equal(["running", "running", "running", "failed"], seen.Select(p => p.SessionStatus));
        Assert.Equal("Interrupted.", seen[^1].ErrorMessage);
    }

    [Fact]
    public async Task A_stream_that_cannot_be_read_and_a_run_that_is_gone_both_end()
    {
        var client = Client(path => path.EndsWith("/stream", StringComparison.Ordinal)
            ? Ok("data: {broken\n")
            : new HttpResponseMessage(HttpStatusCode.NotFound));

        var last = Assert.Single(await Follow(() => client));

        Assert.Equal(("failed", Follower.NotFound), (last.SessionStatus, last.ErrorMessage));
    }

    [Fact]
    public async Task A_finished_stream_is_not_asked_about_and_asking_gives_up()
    {
        var done = Client(path => Ok("data: {\"session_status\":\"completed\"}\n"));
        Assert.Equal("completed", Assert.Single(await Follow(() => done)).SessionStatus);

        var lost = Assert.Single(await Follow(() => throw new ApiException("not ready"), TimeSpan.FromMilliseconds(30)));
        Assert.Equal((Follower.Lost, Follower.LostTouch), (lost.SessionStatus, lost.ErrorMessage));
        Assert.All(Agents.States(lost), s => Assert.NotEqual(StepState.Active, s));

        // An engine that has given up is not waited for.
        var gone = Assert.Single(await Task.Run(async () =>
        {
            var seen = new List<Progress>();
            await foreach (var item in Follower.Follow(
                () => throw new ApiException("not ready"), "run", Every, TimeSpan.FromHours(1), () => BackendSupervisor.GaveUp))
            {
                seen.Add(item);
            }

            return seen;
        }).WaitAsync(Limit));
        Assert.Equal((Follower.Lost, BackendSupervisor.GaveUp), (gone.SessionStatus, gone.ErrorMessage));
    }

    [Fact]
    public void A_chart_can_be_read_at_any_point()
    {
        (string, IReadOnlyList<PricePoint>)[] series =
        [
            ("Portfolio", [new("2026-01-01", 100), new("2026-01-11", 112)]),
            ("Benchmark", [new("2026-01-11", 105)]),
        ];

        Assert.Equal(["2026-01-01", "2026-01-11"], Charts.Days(series));
        Assert.Equal(0, Charts.NearestDay(series, -5, 100));
        Assert.Equal(1, Charts.NearestDay(series, 80, 100));
        var first = Charts.Read(series, 0, 100, 50);
        Assert.Equal((0, "2026-01-01\nPortfolio: 100.00"), (first.X, first.Text));
        var last = Charts.Read(series, 1, 100, 50);
        Assert.Equal((100, "2026-01-11\nPortfolio: 112.00\nBenchmark: 105.00"), (last.X, last.Text));
        // The marks sit on the lines the chart draws.
        var drawn = Charts.Lines(series, 100, 50).Lines;
        Assert.Equal([(0, drawn[0].Points[1].Y), (1, drawn[1].Points[0].Y)], last.Marks);
        Assert.Equal(50, Charts.Read([("one", [new("2026-01-01", 7)])], 0, 100, 50).X);

        Dot[] dots = [new(90, 10, 4, "right", true), new(10, 40, 4, "left", false)];
        Assert.Equal(1, Charts.NearestDot(dots, 80, 12));
        Assert.Equal(0, Charts.NearestDot(dots, 0, 0));

        Assert.Equal((26, 15), Charts.TipPlace(10, 25, 40, 20, 100, 100));
        Assert.Equal((34, 80), Charts.TipPlace(90, 99, 40, 20, 100, 100));
        Assert.Equal((0, 0), Charts.TipPlace(10, 0, 400, 20, 100, 100));
        var dot = Charts.Scatter([new() { Name = "A", SharpeRatio = 1.5, PeRatio = "25.00", Roe = "20.00%" }], 10, 10).Dots[0];
        Assert.EndsWith("Sharpe 1.50 · P/E 25.00 · ROE 20.00%", dot.Label, StringComparison.Ordinal);
    }

    [Fact]
    public void The_price_chart_says_when_it_is_waiting_or_has_nothing()
    {
        var session = new SessionDetail();
        Assert.Equal(Results.LoadingPrices, Assert.IsType<Note>(Results.PriceChart(session, null)[1]).Text);
        Assert.Equal(Results.NoPrices, Assert.IsType<Note>(Results.PriceChart(session, new Dictionary<string, List<PricePoint>>())[1]).Text);
        var found = Results.PriceChart(session, new Dictionary<string, List<PricePoint>> { ["A"] = [new("2026-01-01", 100)] });
        Assert.IsType<LineChart>(found[1]);
        Assert.Contains(Results.Build(session, null), b => b is PriceSection);
    }

    [Fact]
    public void Columns_that_need_explaining_are_explained()
    {
        var session = new SessionDetail
        {
            AnalyzedMetrics = [new() { Ticker = "A", Name = "Alpha", InstrumentType = "Stocks" }],
            Backtest = new() { ScreenValidation = new() { Periods = 1 } },
        };

        var tables = Results.Build(session, null).OfType<Table>().ToList();
        var help = tables.SelectMany(t => t.Help?.Keys ?? []).ToList();

        Assert.All(
            new[] { "Excess return", "Beat average", "Rank corr.", "Fall vs average", "Alpha", "Goal Fit" },
            column => Assert.Contains(column, help));
        Assert.All(tables.Where(t => t.Help is not null), t => Assert.All(t.Help!.Keys, k => Assert.Contains(k, t.Headers)));
    }

    [Fact]
    public void Errors_are_said_plainly_and_logged_without_their_message()
    {
        Assert.Equal("No.", Failures.Describe(new ApiException("No.")));
        Assert.EndsWith("Your past analyses are safe.", Failures.Describe(new IOException("Disk.")), StringComparison.Ordinal);
        Assert.DoesNotContain("secret", Failures.ForLog(new InvalidOperationException("secret")), StringComparison.Ordinal);
    }

    [Fact]
    public void The_installer_waits_for_the_running_app()
    {
        var folder = new DirectoryInfo(AppContext.BaseDirectory);
        while (folder is not null && !File.Exists(Path.Combine(folder.FullName, "installer", "aifrs.iss")))
        {
            folder = folder.Parent;
        }

        var script = File.ReadAllText(Path.Combine(folder!.FullName, "installer", "aifrs.iss"));
        Assert.Contains("\nAppMutex=" + SingleInstance.RunningName, script.ReplaceLineEndings("\n"), StringComparison.Ordinal);
    }
}

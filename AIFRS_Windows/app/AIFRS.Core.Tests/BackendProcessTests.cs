using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Threading.Channels;

namespace AIFRS.Core.Tests;

public class BackendProcessTests
{
    private static bool IsRunning(int id)
    {
        try
        {
            using var process = Process.GetProcessById(id);
            return !process.HasExited;
        }
        catch (ArgumentException)
        {
            return false;
        }
    }

    [Fact]
    public async Task StartsAnswersAndStops()
    {
        var backend = await BackendProcess.StartAsync(TestBackend.Path);
        var id = backend.ProcessId;
        using var response = await backend.Client.GetAsync("health");
        Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        Assert.True(backend.Port > 0);
        Assert.False(backend.HasExited);

        using var stranger = new HttpClient();
        using var refused = await stranger.GetAsync($"http://127.0.0.1:{backend.Port}/health");
        Assert.Equal(HttpStatusCode.Unauthorized, refused.StatusCode);

        await backend.DisposeAsync();
        Assert.False(IsRunning(id));
    }

    [Fact]
    public async Task StopsABackendThatNoLongerAnswers()
    {
        var backend = await BackendProcess.StartAsync(TestBackend.Path);
        var id = backend.ProcessId;
        backend.Client.Dispose();

        await backend.DisposeAsync();

        Assert.False(IsRunning(id));
    }

    [Fact]
    public async Task ReportsAProgramThatIsMissing()
    {
        var error = await Assert.ThrowsAsync<BackendStartException>(
            () => BackendProcess.StartAsync(TestBackend.Path + ".missing"));
        Assert.Contains("could not be started", error.Message);
    }

    [Fact]
    public async Task ReportsABackendThatStopsWhileStarting()
    {
        // A token this short is refused, so the backend exits before it is ready.
        var short_token = new Dictionary<string, string> { ["AIFRS_TOKEN"] = "short" };
        var error = await Assert.ThrowsAsync<BackendStartException>(
            () => BackendProcess.StartAsync(TestBackend.Path, short_token));
        Assert.Contains("stopped while starting", error.Message);
    }

    [Fact]
    public async Task GivesUpOnAProgramThatNeverReports()
    {
        var error = await Assert.ThrowsAsync<BackendStartException>(
            () => BackendProcess.StartAsync(TestBackend.Path, timeout: TimeSpan.Zero));
        Assert.Contains("did not start in time", error.Message);
    }

    /// <summary>A proxy setting that exempts nothing, this PC included.</summary>
    private sealed class ProxyForPort(Uri proxy) : IWebProxy
    {
        public int Port { get; set; }

        public ICredentials? Credentials { get; set; }

        public Uri GetProxy(Uri destination) => proxy;

        public bool IsBypassed(Uri host) => host.Port != Port;
    }

    [Fact]
    public async Task NeverGoesThroughAProxy()
    {
        using var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        var proxy = new ProxyForPort(new Uri($"http://{listener.LocalEndpoint}"));
        var before = HttpClient.DefaultProxy;
        HttpClient.DefaultProxy = proxy;
        try
        {
            await using var backend = await BackendProcess.StartAsync(TestBackend.Path);
            proxy.Port = backend.Port;
            using var cancel = new CancellationTokenSource(TimeSpan.FromSeconds(20));
            using var response = await backend.Client.GetAsync("health", cancel.Token);
            Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            Assert.False(listener.Pending(), "the proxy was asked for the backend");
        }
        finally
        {
            HttpClient.DefaultProxy = before;
        }
    }

    [Fact]
    public async Task KeepsWhatTheBackendSaysInABoundedLog()
    {
        var folder = Path.Combine(Path.GetTempPath(), Path.GetRandomFileName());
        var file = Path.Combine(folder, "engine.log");
        var short_token = new Dictionary<string, string> { ["AIFRS_TOKEN"] = "short" };
        await Assert.ThrowsAsync<BackendStartException>(
            () => BackendProcess.StartAsync(TestBackend.Path, short_token, log: new EngineLog(file)));
        for (var i = 0; i < 100 && !File.Exists(file); i++)
        {
            await Task.Delay(50);
        }

        Assert.Contains("AIFRS_TOKEN must be set", await File.ReadAllTextAsync(file));

        var small = new EngineLog(file, limit: 10);
        small.Write("newer");
        small.Write(null);
        Assert.Contains("AIFRS_TOKEN", await File.ReadAllTextAsync(file + ".previous"));
        Assert.DoesNotContain("AIFRS_TOKEN", await File.ReadAllTextAsync(file));

        // A log that cannot be written is not a reason to stop.
        new EngineLog(folder).Write("lost");
        Directory.Delete(folder, recursive: true);
    }

    [Fact]
    public async Task StartsAStoppedBackendAgainAndGivesUpInTheEnd()
    {
        var said = Channel.CreateUnbounded<(BackendProcess? Backend, string Status)>();
        await using var supervisor = new BackendSupervisor(
            () => BackendProcess.StartAsync(TestBackend.Path),
            (backend, status) => said.Writer.TryWrite((backend, status)));
        var run = supervisor.RunAsync();
        using var patience = new CancellationTokenSource(TimeSpan.FromSeconds(60));

        var ids = new HashSet<int>();
        for (var i = 0; i <= BackendSupervisor.Restarts; i++)
        {
            var (backend, status) = await said.Reader.ReadAsync(patience.Token);
            Assert.Equal(BackendSupervisor.Running, status);
            Assert.True(ids.Add(backend!.ProcessId));
            using (var process = Process.GetProcessById(backend.ProcessId))
            {
                process.Kill();
            }

            var (none, after) = await said.Reader.ReadAsync(patience.Token);
            Assert.Null(none);
            Assert.Equal(
                i < BackendSupervisor.Restarts ? BackendSupervisor.Restarting : BackendSupervisor.GaveUp, after);
        }

        await run.WaitAsync(patience.Token);
    }

    [Theory]
    [InlineData(false, "could not be started")]
    [InlineData(true, "disk full")]
    public async Task SaysWhyItCouldNotStart(bool unexpected, string expected)
    {
        var said = new List<string>();
        await using var supervisor = new BackendSupervisor(
            () => unexpected
                ? Task.FromException<BackendProcess>(new IOException("disk full"))
                : BackendProcess.StartAsync(TestBackend.Path + ".missing"),
            (_, status) => said.Add(status));

        await supervisor.RunAsync();

        Assert.Contains(expected, Assert.Single(said));
    }

    [Fact]
    public async Task ClosingStopsTheBackendWithoutCallingItAFailure()
    {
        var said = new List<string>();
        var running = new TaskCompletionSource<int>();
        var supervisor = new BackendSupervisor(
            () => BackendProcess.StartAsync(TestBackend.Path),
            (backend, status) =>
            {
                said.Add(status);
                running.TrySetResult(backend!.ProcessId);
            });
        var run = supervisor.RunAsync();
        var id = await running.Task.WaitAsync(TimeSpan.FromSeconds(30));

        await supervisor.DisposeAsync();

        Assert.False(IsRunning(id));
        Assert.Equal([BackendSupervisor.Running], said);
        GC.KeepAlive(run);
    }

    [Fact]
    public async Task ClosingWhileStartingStopsWhatStarted()
    {
        var starting = new TaskCompletionSource<BackendProcess>();
        var supervisor = new BackendSupervisor(() => starting.Task, (_, _) => Assert.Fail("nothing to report"));
        var run = supervisor.RunAsync();
        await supervisor.DisposeAsync();
        var backend = await BackendProcess.StartAsync(TestBackend.Path);
        var id = backend.ProcessId;

        starting.SetResult(backend);
        await run;

        Assert.False(IsRunning(id));
    }

    [Fact]
    public void OneInstanceHoldsADataFolder()
    {
        var folder = Path.Combine(Path.GetTempPath(), Path.GetRandomFileName());
        using (var first = SingleInstance.TryClaim(folder))
        {
            Assert.NotNull(first);
            Assert.Null(SingleInstance.TryClaim(folder));
            using var other = SingleInstance.TryClaim(folder + "-other");
            Assert.NotNull(other);
        }

        using var later = SingleInstance.TryClaim(folder);
        Assert.NotNull(later);
    }

    [Fact]
    public void TokensAreLongAndNeverRepeat()
    {
        var first = BackendProcess.NewToken();
        Assert.Equal(64, first.Length);
        Assert.NotEqual(first, BackendProcess.NewToken());
    }
}

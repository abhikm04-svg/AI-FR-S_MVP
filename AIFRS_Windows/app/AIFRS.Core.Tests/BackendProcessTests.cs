using System.Diagnostics;
using System.Net;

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

    [Fact]
    public void TokensAreLongAndNeverRepeat()
    {
        var first = BackendProcess.NewToken();
        Assert.Equal(64, first.Length);
        Assert.NotEqual(first, BackendProcess.NewToken());
    }
}

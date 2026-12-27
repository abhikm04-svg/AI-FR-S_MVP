using System.Diagnostics;
using System.Net;
using AIFRS.Core;
using FlaUI.Core.Definitions;
using FlaUI.Core.Tools;

namespace AIFRS.UITests;

public class InstallTests
{
    private static Process Backend()
    {
        var running = Retry.WhileNull(
            () => Process.GetProcessesByName(InstalledApp.BackendName).SingleOrDefault(),
            TimeSpan.FromSeconds(30)).Result;
        Assert.NotNull(running);
        return running;
    }

    /// <summary>The local addresses a process listens on, as netstat reports them.</summary>
    private static List<string> ListeningAddresses(int processId)
    {
        using var netstat = Process.Start(new ProcessStartInfo("netstat", "-ano -p TCP")
        {
            RedirectStandardOutput = true,
            UseShellExecute = false,
        })!;
        var output = netstat.StandardOutput.ReadToEnd();
        netstat.WaitForExit();
        return output.Split('\n')
            .Select(line => line.Split(' ', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
            .Where(f => f.Length == 5 && f[3] == "LISTENING" && f[4] == processId.ToString())
            .Select(f => f[1])
            .ToList();
    }

    [Fact]
    public async Task TheAppStartsItsBackendAndStopsItOnExit()
    {
        using var app = InstalledApp.Launch();
        app.WaitForText("BackendStatus", "is running");
        InstalledApp.Screenshot("running");

        var backend = Backend();
        Assert.StartsWith(InstalledApp.Folder, backend.MainModule!.FileName, StringComparison.OrdinalIgnoreCase);

        var address = Assert.Single(ListeningAddresses(backend.Id));
        Assert.StartsWith("127.0.0.1:", address);
        using var stranger = new HttpClient();
        using var refused = await stranger.GetAsync($"http://{address}/health");
        Assert.Equal(HttpStatusCode.Unauthorized, refused.StatusCode);

        app.Window.Close();
        Assert.True(Retry.WhileFalse(() => app.Application.HasExited, TimeSpan.FromSeconds(30)).Success, "app exited");
        Assert.True(backend.WaitForExit(15_000), "backend exited");
    }

    [Fact]
    public void OpeningItAgainKeepsToOneWindowAndOneEngine()
    {
        using var app = InstalledApp.Launch();
        app.WaitForText("BackendStatus", "is running");
        var backend = Backend();

        var window = app.Window.Patterns.Window.Pattern;
        window.SetWindowVisualState(WindowVisualState.Maximized);

        using var second = Process.Start(InstalledApp.Executable);
        Assert.True(second.WaitForExit(30_000), "the second launch ended");

        Assert.False(app.Application.HasExited);
        Assert.Equal(backend.Id, Backend().Id);
        Assert.Equal(WindowVisualState.Maximized, window.WindowVisualState.Value);
    }

    [Fact]
    public void AnEngineThatStopsIsStartedAgain()
    {
        using var app = InstalledApp.Launch();
        app.WaitForText("BackendStatus", "is running");
        var first = Backend();

        first.Kill();
        Assert.True(first.WaitForExit(15_000), "the engine ended");

        Assert.True(
            Retry.WhileFalse(
                () => Process.GetProcessesByName(InstalledApp.BackendName).Any(p => p.Id != first.Id),
                TimeSpan.FromSeconds(30)).Success,
            "another engine started");
        app.WaitForText("BackendStatus", "is running");
    }

    [Fact]
    public void TheBackendDoesNotOutliveAKilledApp()
    {
        using var app = InstalledApp.Launch();
        app.WaitForText("BackendStatus", "is running");
        var backend = Backend();

        app.Application.Kill();

        Assert.True(backend.WaitForExit(15_000), "backend exited");
    }

    [Fact]
    public void TheInstalledFilesHoldNoCredentials() =>
        Assert.Empty(CredentialScanner.Scan(InstalledApp.Folder));

    [Theory]
    [InlineData("LICENSE")]
    [InlineData("NOTICE")]
    [InlineData("THIRD-PARTY-NOTICES.txt")]
    [InlineData("DISCLAIMER.txt")]
    public void TheLicencesAndDisclaimerAreInstalled(string name) =>
        Assert.True(new FileInfo(Path.Combine(InstalledApp.Folder, name)) is { Exists: true, Length: > 50 }, name);
}

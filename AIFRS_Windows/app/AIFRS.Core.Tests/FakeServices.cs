using System.Diagnostics;

namespace AIFRS.Core.Tests;

/// <summary>The stand-in for every outside service (backend/examples/fakes.rs).</summary>
public sealed class FakeServices : IDisposable
{
    private readonly Process _process;

    public FakeServices()
    {
        var name = OperatingSystem.IsWindows() ? "fakes.exe" : "fakes";
        var path = Path.Combine(Path.GetDirectoryName(TestBackend.Path)!, "examples", name);
        _process = Process.Start(new ProcessStartInfo(path)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
        })!;
        const string prefix = "AIFRS_FAKES ";
        var line = _process.StandardOutput.ReadLine();
        Address = line is not null && line.StartsWith(prefix, StringComparison.Ordinal)
            ? line[prefix.Length..]
            : throw new InvalidOperationException("The fake services did not start: cargo build --examples");
    }

    public string Address { get; }

    public void Dispose()
    {
        _process.StandardInput.Close();
        if (!_process.WaitForExit(5000))
        {
            _process.Kill();
        }

        _process.Dispose();
    }
}

/// <summary>A real backend with its own data folder, talking only to the fakes.</summary>
public sealed class Engine : IAsyncLifetime
{
    private readonly FakeServices _fakes = new();
    private BackendProcess _backend = null!;

    public string Folder { get; } = Directory.CreateTempSubdirectory("aifrs-engine-").FullName;

    public ApiClient Api { get; private set; } = null!;

    public async Task InitializeAsync()
    {
        _backend = await BackendProcess.StartAsync(TestBackend.Path, new Dictionary<string, string>
        {
            ["AIFRS_DATA_DIR"] = Folder,
            ["AIFRS_SOURCES"] = _fakes.Address,
        });
        Api = new ApiClient(_backend.Client, AppData.UserId(Folder));
        // Mutual funds are screened from the local database, which the first ingestion fills.
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(120));
        while ((await Api.Ingestion()).Run?.Status != "completed")
        {
            await Task.Delay(100, limit.Token);
        }
    }

    public async Task DisposeAsync()
    {
        await _backend.DisposeAsync();
        _fakes.Dispose();
    }
}

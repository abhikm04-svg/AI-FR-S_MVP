using AIFRS.TestSupport;

namespace AIFRS.Core.Tests;

/// <summary>A real backend with its own data folder, talking only to the fakes.</summary>
public sealed class Engine : IAsyncLifetime
{
    private readonly FakeServices _fakes = new(Path.Combine(
        Path.GetDirectoryName(TestBackend.Path)!, "examples", OperatingSystem.IsWindows() ? "fakes.exe" : "fakes"));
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

namespace AIFRS.Core;

/// <summary>
/// Keeps the backend running: starts it, checks that it answers, and starts it again if it stops
/// unexpectedly. Every change is reported with words that are safe to show.
/// </summary>
/// <param name="start">Starts one backend.</param>
/// <param name="report">The running backend, or none, and what to say about it.</param>
public sealed class BackendSupervisor(Func<Task<BackendProcess>> start, Action<BackendProcess?, string> report)
    : IAsyncDisposable
{
    public const int Restarts = 3;
    public const string Running = "The analysis engine is running.";
    public const string Restarting = "The analysis engine stopped. Starting it again…";
    public const string GaveUp = "The analysis engine keeps stopping. Close AIFRS and open it again.";

    private BackendProcess? _backend;
    private volatile bool _closed;

    public async Task RunAsync()
    {
        for (var restarts = 0; !_closed; restarts++)
        {
            try
            {
                var backend = await start();
                _backend = backend;
                if (_closed)
                {
                    await DisposeAsync();
                    return;
                }

                using (var response = await backend.Client.GetAsync("health"))
                {
                    response.EnsureSuccessStatusCode();
                }

                report(backend, Running);
                await backend.Exited;
                if (_closed)
                {
                    return;
                }

                report(null, restarts < Restarts ? Restarting : GaveUp);
                await Release();
                if (restarts >= Restarts)
                {
                    return;
                }
            }
            // Every failure is shown: an unobserved one would leave "Starting…" on screen for good.
            catch (Exception error)
            {
                await Release();
                if (!_closed)
                {
                    report(null, error is BackendStartException
                        ? error.Message
                        : $"The analysis engine could not be started: {error.Message}");
                }

                return;
            }
        }
    }

    public async ValueTask DisposeAsync()
    {
        _closed = true;
        await Release();
    }

    private async ValueTask Release()
    {
        if (Interlocked.Exchange(ref _backend, null) is { } backend)
        {
            await backend.DisposeAsync().ConfigureAwait(false);
        }
    }
}

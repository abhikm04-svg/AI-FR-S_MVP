using System.Diagnostics;
using System.Net.Http.Headers;
using System.Security.Cryptography;

namespace AIFRS.Core;

/// <summary>The backend could not be started. The message is safe to show.</summary>
public sealed class BackendStartException(string message, Exception? inner = null) : Exception(message, inner);

/// <summary>
/// Starts aifrs-backend.exe with a fresh token, waits for its port and stops it again. The backend
/// also exits by itself when our end of its stdin closes, so it cannot outlive the app.
/// </summary>
public sealed class BackendProcess : IAsyncDisposable
{
    private const string ReadyPrefix = "AIFRS_READY port=";
    private static readonly TimeSpan StopTimeout = TimeSpan.FromSeconds(5);

    private readonly Process _process;
    private readonly IDisposable? _job;

    private BackendProcess(Process process, IDisposable? job, HttpClient client, int port)
    {
        _process = process;
        _job = job;
        Client = client;
        Port = port;
        Exited = process.WaitForExitAsync();
    }

    public int Port { get; }

    /// <summary>A client that already carries the address and token.</summary>
    public HttpClient Client { get; }

    public int ProcessId => _process.Id;

    public bool HasExited => _process.HasExited;

    /// <summary>Completes when the backend's process has ended, for whatever reason.</summary>
    public Task Exited { get; }

    public static string NewToken() => Convert.ToHexString(RandomNumberGenerator.GetBytes(32));

    public static async Task<BackendProcess> StartAsync(
        string executable, IReadOnlyDictionary<string, string>? environment = null, TimeSpan? timeout = null,
        EngineLog? log = null)
    {
        var token = NewToken();
        var start = new ProcessStartInfo(executable)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = log is not null,
        };
        // The token goes in the environment: other programs can read a command line.
        start.Environment["AIFRS_TOKEN"] = token;
        foreach (var (name, value) in environment ?? new Dictionary<string, string>())
        {
            start.Environment[name] = value;
        }

        Process process;
        try
        {
            process = Process.Start(start)!;
        }
        catch (Exception error) when (error is System.ComponentModel.Win32Exception or InvalidOperationException)
        {
            throw new BackendStartException($"The analysis engine could not be started: {error.Message}", error);
        }

        var job = KillOnCloseJob.TryAssign(process);
        if (log is not null)
        {
            process.ErrorDataReceived += (_, line) => log.Write(line.Data);
            process.BeginErrorReadLine();
        }

        try
        {
            var port = await ReadPortAsync(process, timeout ?? TimeSpan.FromSeconds(30));
            // Never through the PC's proxy, which would be handed the token and any key being saved.
            var client = new HttpClient(new SocketsHttpHandler { UseProxy = false })
            {
                BaseAddress = new Uri($"http://127.0.0.1:{port}/"),
            };
            client.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Bearer", token);
            return new BackendProcess(process, job, client, port);
        }
        catch
        {
            Kill(process);
            process.Dispose();
            job?.Dispose();
            throw;
        }
    }

    private static async Task<int> ReadPortAsync(Process process, TimeSpan timeout)
    {
        using var cancel = new CancellationTokenSource(timeout);
        try
        {
            while (await process.StandardOutput.ReadLineAsync(cancel.Token) is { } line)
            {
                if (line.StartsWith(ReadyPrefix, StringComparison.Ordinal)
                    && int.TryParse(line.AsSpan(ReadyPrefix.Length), out var port))
                {
                    // Keep draining, so a chatty backend never blocks on a full pipe.
                    _ = process.StandardOutput.BaseStream.CopyToAsync(Stream.Null, CancellationToken.None);
                    return port;
                }
            }
        }
        catch (OperationCanceledException error)
        {
            throw new BackendStartException("The analysis engine did not start in time.", error);
        }

        throw new BackendStartException("The analysis engine stopped while starting.");
    }

    public async ValueTask DisposeAsync()
    {
        try
        {
            using var cancel = new CancellationTokenSource(StopTimeout);
            using var response = await Client.PostAsync("shutdown", null, cancel.Token);
        }
        catch (Exception error) when (error is HttpRequestException or OperationCanceledException or ObjectDisposedException)
        {
            // Closing stdin below asks the same thing.
        }

        try
        {
            _process.StandardInput.Close();
            using var cancel = new CancellationTokenSource(StopTimeout);
            await _process.WaitForExitAsync(cancel.Token);
        }
        catch (Exception error) when (error is OperationCanceledException or IOException)
        {
            Kill(_process);
        }

        Client.Dispose();
        _process.Dispose();
        _job?.Dispose();
    }

    private static void Kill(Process process)
    {
        try
        {
            process.Kill(entireProcessTree: true);
            process.WaitForExit(StopTimeout);
        }
        catch (InvalidOperationException)
        {
            // It had already exited.
        }
    }
}

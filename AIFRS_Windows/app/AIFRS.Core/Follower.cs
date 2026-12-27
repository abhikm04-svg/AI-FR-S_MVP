using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Text.Json;

namespace AIFRS.Core;

public static class Follower
{
    public const string NotFound = "This analysis could not be found.";
    public const string LostTouch = "AIFRS stopped checking on this analysis. It may still be running.";

    /// <summary>The status given when the run's end was not seen.</summary>
    public const string Lost = "lost";

    /// <summary>
    /// A run's progress until it ends. When the stream stops short (the engine restarted, or the
    /// stream reached its time limit) the run is asked about every so often instead.
    /// </summary>
    /// <param name="api">The client for the engine now running; it changes when the engine restarts.</param>
    /// <param name="givenUp">Why the engine will not run again, once that is so.</param>
    public static async IAsyncEnumerable<Progress> Follow(
        Func<ApiClient> api, string id, TimeSpan every, TimeSpan limit,
        Func<string?>? givenUp = null, [EnumeratorCancellation] CancellationToken cancel = default)
    {
        IAsyncEnumerator<Progress>? stream = null;
        try
        {
            while (true)
            {
                try
                {
                    stream ??= api().Watch(id, cancel).GetAsyncEnumerator(cancel);
                    if (!await stream.MoveNextAsync())
                    {
                        break;
                    }
                }
                catch (Exception error) when (!cancel.IsCancellationRequested && error is ApiException
                    or HttpRequestException or IOException or ObjectDisposedException or JsonException
                    or OperationCanceledException)
                {
                    break;
                }

                yield return stream.Current;
                if (Ended(stream.Current.SessionStatus))
                {
                    yield break;
                }
            }
        }
        finally
        {
            if (stream is not null)
            {
                await stream.DisposeAsync();
            }
        }

        var waited = Stopwatch.StartNew();
        while (waited.Elapsed < limit && givenUp?.Invoke() is null)
        {
            await Task.Delay(every, cancel);
            Progress progress;
            try
            {
                var session = await api().Session(id);
                progress = new(session.Status, null, null, session.ErrorMessage);
            }
            catch (ApiException error) when (error.Status == 404)
            {
                progress = new("failed", null, null, NotFound);
            }
            catch (ApiException)
            {
                // The engine is still starting.
                continue;
            }

            yield return progress;
            if (Ended(progress.SessionStatus))
            {
                yield break;
            }
        }

        yield return new(Lost, null, null, givenUp?.Invoke() ?? LostTouch);
    }

    private static bool Ended(string status) => status is "completed" or "failed";
}

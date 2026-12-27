namespace AIFRS.Core;

/// <summary>
/// What the backend reports on its error output, kept so a failure can be diagnosed. The backend
/// never writes keys there. The file is bounded, and writing it can never stop the app.
/// </summary>
public sealed class EngineLog(string file, long limit = 1_000_000)
{
    private readonly object _gate = new();

    public void Write(string? line)
    {
        if (line is null)
        {
            return;
        }

        lock (_gate)
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(file))!);
                if (File.Exists(file) && new FileInfo(file).Length >= limit)
                {
                    File.Move(file, file + ".previous", overwrite: true);
                }

                File.AppendAllText(file, $"{DateTime.UtcNow:u} {line}{Environment.NewLine}");
            }
            catch (Exception error) when (error is IOException or UnauthorizedAccessException)
            {
                // Losing a line of the log is the lesser harm.
            }
        }
    }
}

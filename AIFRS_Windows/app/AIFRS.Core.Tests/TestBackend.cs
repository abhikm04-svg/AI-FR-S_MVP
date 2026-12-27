namespace AIFRS.Core.Tests;

/// <summary>The real backend binary, built by cargo before these tests run.</summary>
internal static class TestBackend
{
    public static string Path { get; } = Find();

    private static string Find()
    {
        var name = OperatingSystem.IsWindows() ? "aifrs-backend.exe" : "aifrs-backend";
        var configured = Environment.GetEnvironmentVariable("AIFRS_BACKEND_EXE");
        if (configured is not null)
        {
            return configured;
        }

        for (var folder = new DirectoryInfo(AppContext.BaseDirectory); folder is not null; folder = folder.Parent)
        {
            var candidate = System.IO.Path.Combine(folder.FullName, "backend", "target", "debug", name);
            if (File.Exists(candidate))
            {
                return candidate;
            }
        }

        throw new FileNotFoundException("Build the backend first: cargo build (in AIFRS_Windows/backend).");
    }
}

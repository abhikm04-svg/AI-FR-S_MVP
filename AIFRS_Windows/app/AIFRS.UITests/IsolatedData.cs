using System.Runtime.CompilerServices;

namespace AIFRS.UITests;

/// <summary>The app started by these tests keeps its data in a temporary folder and reach no
/// outside service: nothing listens on the stand-in's port.</summary>
internal static class IsolatedData
{
    [ModuleInitializer]
    internal static void Use()
    {
        var folder = Path.Combine(Path.GetTempPath(), $"aifrs-ui-tests-{Environment.ProcessId}");
        Environment.SetEnvironmentVariable("AIFRS_DATA_DIR", folder);
        Environment.SetEnvironmentVariable("AIFRS_SOURCES", "http://127.0.0.1:9");
    }
}

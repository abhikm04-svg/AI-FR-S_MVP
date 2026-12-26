using System.Runtime.CompilerServices;

namespace AIFRS.Core.Tests;

/// <summary>Backends started by these tests keep their data in a temporary folder and reach no
/// outside service: nothing listens on the stand-in's port.</summary>
internal static class IsolatedData
{
    [ModuleInitializer]
    internal static void Use()
    {
        var folder = Path.Combine(Path.GetTempPath(), $"aifrs-core-tests-{Environment.ProcessId}");
        Environment.SetEnvironmentVariable("AIFRS_DATA_DIR", folder);
        Environment.SetEnvironmentVariable("AIFRS_SOURCES", "http://127.0.0.1:9");
    }
}

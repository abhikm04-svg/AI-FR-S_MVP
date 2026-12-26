using System.Runtime.CompilerServices;

namespace AIFRS.UITests;

/// <summary>The app started by these tests keeps its data in a temporary folder and reaches no
/// outside service: nothing listens on the stand-in's port unless a test starts the fakes.</summary>
internal static class IsolatedData
{
    public const string Nowhere = "http://127.0.0.1:9";

    [ModuleInitializer]
    internal static void Use() => Fresh(Nowhere);

    /// <summary>A new, empty data folder for the next app to be started.</summary>
    public static string Fresh(string sources)
    {
        var folder = Directory.CreateTempSubdirectory("aifrs-ui-tests-").FullName;
        Environment.SetEnvironmentVariable("AIFRS_DATA_DIR", folder);
        Environment.SetEnvironmentVariable("AIFRS_SOURCES", sources);
        return folder;
    }
}

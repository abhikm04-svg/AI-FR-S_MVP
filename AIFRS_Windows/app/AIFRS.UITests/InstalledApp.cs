using System.Diagnostics;
using FlaUI.Core;
using FlaUI.Core.AutomationElements;
using FlaUI.Core.Capturing;
using FlaUI.Core.Tools;
using FlaUI.UIA3;

[assembly: CollectionBehavior(DisableTestParallelization = true)]

namespace AIFRS.UITests;

/// <summary>The installed AIFRS.exe, driven through UI Automation.</summary>
internal sealed class InstalledApp : IDisposable
{
    public const string BackendName = "aifrs-backend";
    private static readonly TimeSpan Patience = TimeSpan.FromSeconds(60);

    private readonly UIA3Automation _automation = new();

    private InstalledApp(Application application) => Application = application;

    public static string Folder => Path.GetDirectoryName(Executable)!;

    public static string Executable =>
        Environment.GetEnvironmentVariable("AIFRS_APP")
        ?? throw new InvalidOperationException("Set AIFRS_APP to the installed AIFRS.exe.");

    public Application Application { get; }

    public Window Window => Application.GetMainWindow(_automation, Patience)
        ?? throw new InvalidOperationException("The window did not appear.");

    public static InstalledApp Launch()
    {
        foreach (var stale in Process.GetProcessesByName(BackendName))
        {
            stale.Kill();
            stale.WaitForExit(5000);
        }

        return new InstalledApp(Application.Launch(Executable));
    }

    public AutomationElement Find(string automationId) =>
        Retry.WhileNull(
            () => Window.FindFirstDescendant(by => by.ByAutomationId(automationId)),
            Patience).Result
        ?? throw new InvalidOperationException($"No element '{automationId}'.");

    public void WaitForText(string automationId, string expected)
    {
        var found = Retry.WhileFalse(() => Find(automationId).Name.Contains(expected), Patience).Success;
        Assert.True(found, $"'{automationId}' says '{Find(automationId).Name}', not '{expected}'.");
    }

    /// <summary>Saved next to the test results, and uploaded by CI when a test fails.</summary>
    public static void Screenshot(string name)
    {
        var folder = Environment.GetEnvironmentVariable("AIFRS_SCREENSHOTS") ?? Path.GetTempPath();
        Directory.CreateDirectory(folder);
        Capture.Screen().ToFile(Path.Combine(folder, name + ".png"));
    }

    public void Dispose()
    {
        if (!Application.HasExited)
        {
            Application.Kill();
        }

        Application.Dispose();
        _automation.Dispose();
    }
}

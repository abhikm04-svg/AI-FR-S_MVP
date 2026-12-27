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
        KillLeftovers();
        return new InstalledApp(Application.Launch(Executable));
    }

    public static void KillLeftovers()
    {
        // A leftover app would be handed this launch, and a leftover backend holds the data folder.
        foreach (var stale in Process.GetProcessesByName("AIFRS").Concat(Process.GetProcessesByName(BackendName)))
        {
            stale.Kill();
            stale.WaitForExit(5000);
        }
    }

    public bool Has(string automationId) =>
        Window.FindFirstDescendant(by => by.ByAutomationId(automationId)) is not null;

    /// <summary>Presses a button, a navigation item or a dialog's button.</summary>
    public void Press(AutomationElement element)
    {
        Assert.True(Retry.WhileFalse(() => element.IsEnabled, Patience).Success, $"'{element.Name}' is enabled");
        if (element.Patterns.Invoke.PatternOrDefault is { } invoke)
        {
            invoke.Invoke();
        }
        else
        {
            element.Click();
        }
    }

    public void Press(string automationId) => Press(Find(automationId));

    /// <summary>What is drawn at a point on the screen, for a failure's message.</summary>
    public string Under(System.Drawing.Point point)
    {
        var element = _automation.FromPoint(point);
        return $"{element.Properties.ControlType.ValueOrDefault} '{element.Properties.Name.ValueOrDefault}' {element.Properties.AutomationId.ValueOrDefault}";
    }

    public AutomationElement Named(string name) =>
        Retry.WhileNull(() => Window.FindFirstDescendant(by => by.ByName(name)), Patience).Result
        ?? throw new InvalidOperationException($"Nothing is named '{name}'.");

    /// <summary>The rows of past analyses now listed, newest first.</summary>
    public AutomationElement[] Analyses() => Window.FindAllDescendants()
        .Where(e => e.Properties.AutomationId.ValueOrDefault?.StartsWith("View-", StringComparison.Ordinal) == true)
        .ToArray();

    /// <summary>The newest past analysis, once listed.</summary>
    public AutomationElement Analysis() =>
        Retry.WhileNull(() => Analyses().FirstOrDefault(), Patience).Result
        ?? throw new InvalidOperationException("No analysis is listed. " + ScreenText());

    /// <summary>Every piece of text now on the screen.</summary>
    public string ScreenText() => string.Join(
        "\n", Window.FindAllDescendants().Select(e => e.Properties.Name.ValueOrDefault ?? ""));

    public AutomationElement Find(string automationId) =>
        Retry.WhileNull(
            () => Window.FindFirstDescendant(by => by.ByAutomationId(automationId)),
            Patience).Result
        ?? throw new InvalidOperationException($"No element '{automationId}'.");

    /// <summary>The bottom line speaks of the engine only until it runs.</summary>
    public void WaitUntilReady()
    {
        Find("ShortNotice");
        Assert.True(
            Retry.WhileTrue(() => Has("BackendStatus"), Patience).Success,
            "the engine is running: " + ScreenText());
    }

    public void WaitForText(string automationId, string expected)
    {
        // An element with no text yet has no name at all.
        string Says()
        {
            try
            {
                return Find(automationId).Properties.Name.ValueOrDefault ?? "";
            }
            catch (System.Runtime.InteropServices.COMException)
            {
                // UI Automation can fail while the window is still redrawing; ask again.
                return "";
            }
            catch (InvalidOperationException)
            {
                // Not there: the failure below says what is on the screen instead.
                return "";
            }
        }

        var found = Retry.WhileFalse(() => Says().Contains(expected), Patience).Success;
        Assert.True(found, $"'{automationId}' says '{Says()}', not '{expected}'. On screen: {ScreenText()}");
    }

    /// <summary>Saved next to the test results, and uploaded by CI when a test fails.</summary>
    public static void Screenshot(string name)
    {
        var folder = Environment.GetEnvironmentVariable("AIFRS_SCREENSHOTS") ?? Path.GetTempPath();
        Directory.CreateDirectory(folder);
        Capture.Screen().ToFile(Path.Combine(folder, name + ".png"));
    }

    /// <summary>A small picture of the window, which the build prints to its log. The data on screen
    /// is invented.</summary>
    public static void Shot(InstalledApp app, string name)
    {
        var folder = Path.Combine(Environment.GetEnvironmentVariable("AIFRS_SCREENSHOTS") ?? Path.GetTempPath(), "shots");
        Directory.CreateDirectory(folder);
        using var whole = Capture.Element(app.Window);
        var width = Math.Min(1000, whole.Bitmap.Width);
        using var small = new System.Drawing.Bitmap(whole.Bitmap, width, whole.Bitmap.Height * width / whole.Bitmap.Width);
        var jpeg = System.Drawing.Imaging.ImageCodecInfo.GetImageEncoders().Single(c => c.MimeType == "image/jpeg");
        using var quality = new System.Drawing.Imaging.EncoderParameters(1);
        quality.Param[0] = new System.Drawing.Imaging.EncoderParameter(System.Drawing.Imaging.Encoder.Quality, 55L);
        small.Save(Path.Combine(folder, name + ".jpg"), jpeg, quality);
    }

    public void Dispose()
    {
        if (!Application.HasExited)
        {
            Application.Kill();
            Retry.WhileFalse(() => Application.HasExited, TimeSpan.FromSeconds(15));
        }

        Application.Dispose();
        _automation.Dispose();
    }
}

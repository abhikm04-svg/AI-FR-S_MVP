using System.Diagnostics;
using AIFRS.TestSupport;
using FlaUI.Core.AutomationElements;
using FlaUI.Core.Input;
using FlaUI.Core.Tools;

namespace AIFRS.UITests;

public partial class JourneyTests
{
    private static string Setting(string variable) =>
        Environment.GetEnvironmentVariable(variable)
        ?? throw new InvalidOperationException($"Set {variable}.");

    private static void Quietly(string program)
    {
        using var run = Process.Start(program, ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
        Assert.True(run.WaitForExit(TimeSpan.FromMinutes(3)), program + " finished");
        Assert.Equal(0, run.ExitCode);
    }

    private static void Uninstall()
    {
        InstalledApp.KillLeftovers();
        Quietly(Path.Combine(InstalledApp.Folder, "unins000.exe"));
        // The uninstaller hands over to a copy of itself, which deletes its own program last. Installing
        // before then would be given a second uninstaller, and the first would vanish under it.
        var own = Path.Combine(InstalledApp.Folder, "unins000.exe");
        Assert.True(Retry.WhileTrue(() => File.Exists(InstalledApp.Executable) || File.Exists(own), TimeSpan.FromMinutes(1)).Success);
    }

    private static string Version() => FileVersionInfo.GetVersionInfo(InstalledApp.Executable).FileVersion!;

    private static void Close(InstalledApp app)
    {
        app.Window.Close();
        Assert.True(Retry.WhileFalse(() => app.Application.HasExited, TimeSpan.FromSeconds(30)).Success);
    }

    /// <summary>A person with an earlier release, who has used it, runs the new setup.exe over it. The
    /// data is where the app keeps it on a real PC.</summary>
    [Theory]
    [InlineData("AIFRS_SETUP_0_1_0")]
    [InlineData("AIFRS_SETUP_0_1_1")]
    public void InstallingOverAnEarlierReleaseKeepsWhatThePersonSaved(string release)
    {
        var earlier = Setting(release);
        var setup = Setting("AIFRS_SETUP");
        var data = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "AIFRS");
        // This writes where real data would be, so it runs only where there is none.
        Assert.False(Directory.Exists(data), data + " already holds data");

        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        Environment.SetEnvironmentVariable("AIFRS_DATA_DIR", null);
        var files = Directory.CreateTempSubdirectory("aifrs-upgrade-").FullName;
        var holdings = Path.Combine(files, "portfolio.xlsx");
        InventedWorkbook(holdings, "Beta Flexi Cap Fund", DateOnly.FromDateTime(DateTime.UtcNow).AddDays(-1));
        using (var writer = Process.Start(Path.Combine(Path.GetDirectoryName(Fakes)!, "statements.exe"), [files]))
        {
            writer.WaitForExit();
            Assert.Equal(0, writer.ExitCode);
        }

        try
        {
            Uninstall();
            Quietly(earlier);
            var was = Version();
            using (var app = InstalledApp.Launch())
            {
                app.Press("Acknowledge");
                app.WaitForText("BackendStatus", "is running");

                app.Press("Nav-settings");
                app.Find("Provider").AsComboBox().Select("Gemini");
                app.Find("ApiKey").Focus();
                Keyboard.Type("test-key-123");
                app.Press("SaveProvider");
                app.Press(app.Named("Use it"));
                app.WaitForText("ProviderStatus", "Gemini");

                app.Press("Nav-profile");
                app.Find("Capital").AsTextBox().Text = "500000";
                app.Find("TargetAmount").AsTextBox().Text = "900000";
                Submit(app);
                app.Find("PlanName").AsTextBox().Text = "A home";
                app.Press("SavePlan");
                app.WaitForText("PlanSummary", "Enter what your investments are worth");
                app.Find("EntryValue").AsTextBox().Text = "520000";
                app.Find("EntryInvested").AsTextBox().Text = "500000";
                app.Press("SaveEntry");
                app.WaitForText("PlanSummary", "Chance of reaching the target");

                app.Press("Nav-history");
                app.Press(app.Named("View"));
                app.Find("HoldingsPath").AsTextBox().Text = holdings;
                app.Press("OpenHoldings");
                app.WaitForText("HoldingsFound", "Beta Flexi Cap Fund");
                app.Press("UseHoldings");
                Assert.True(
                    Retry.WhileFalse(() => app.ScreenText().Contains("from a file you opened", StringComparison.Ordinal), TimeSpan.FromMinutes(1)).Success,
                    app.ScreenText());

                app.Press("Nav-portfolio");
                app.Find("StatementPath").AsTextBox().Text = Path.Combine(files, "detailed.pdf");
                app.Find("StatementPassword").Focus();
                Keyboard.Type("ABCDE1234F");
                app.Press("ReadStatement");
                app.WaitForText("ReviewTotals", "₹81,000");
                app.Press("UseStatement");
                app.WaitForText("PortfolioSummary", "in 2 holdings");
                Close(app);
            }

            Quietly(setup);
            Assert.NotEqual(was, Version());

            using var again = InstalledApp.Launch();
            again.WaitForText("BackendStatus", "is running");
            Assert.False(again.Has("Acknowledge"), "the disclaimer was already acknowledged");
            again.Press("Nav-settings");
            again.WaitForText("ProviderStatus", "Gemini");
            again.Press("Nav-history");
            again.Press(again.Named("View"));
            again.Find("CopyReport");
            again.Press("Nav-plans");
            again.Press(again.Named("Open"));
            again.WaitForText("PlanSummary", "Chance of reaching the target");
            Assert.Contains("₹5,20,000", Check(again, "plan-upgraded"), StringComparison.Ordinal);
            again.Press("Nav-portfolio");
            again.WaitForText("PortfolioSummary", "in 2 holdings");
            again.Press("Nav-fundfiles");
            again.Find("FundFiles");
            Assert.Contains("Beta Flexi Cap Fund, as on", again.ScreenText(), StringComparison.Ordinal);
            // The key goes from this PC with the test that saved it.
            again.Press("Nav-settings");
            again.Press("RemoveKey");
            again.WaitForText("ProviderStatus", "not set up");
            Close(again);
        }
        finally
        {
            // The other tests expect the new app.
            InstalledApp.KillLeftovers();
            if (!File.Exists(InstalledApp.Executable))
            {
                Quietly(setup);
            }

            if (Directory.Exists(data))
            {
                Directory.Delete(data, recursive: true);
            }

            Directory.Delete(files, recursive: true);
        }
    }
}

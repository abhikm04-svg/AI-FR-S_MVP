using System.Diagnostics;
using System.Runtime.InteropServices;
using AIFRS.Core;
using AIFRS.TestSupport;
using FlaUI.Core.AutomationElements;
using FlaUI.Core.Definitions;
using FlaUI.Core.Input;
using FlaUI.Core.Tools;

namespace AIFRS.UITests;

/// <summary>A person's way through the installed app, with stand-ins for every outside service.</summary>
public partial class JourneyTests
{
    private static readonly string[] AdviserWords =
        ["Recommended portfolio", "Model portfolio", "Top Recommendations", "Client Profile", "Senior Investment Strategist"];

    private static string Fakes =>
        Environment.GetEnvironmentVariable("AIFRS_FAKES_EXE")
        ?? throw new InvalidOperationException("Set AIFRS_FAKES_EXE to the built fakes example.");

    private static string Flat(string text) => string.Join(' ', text.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries));

    /// <summary>What every screen must have, whatever it shows.</summary>
    private static string Check(InstalledApp app, string screenshot)
    {
        InstalledApp.Screenshot(screenshot);
        Assert.Contains(Flat(Legal.ShortNotice), Flat(app.Find("ShortNotice").Name), StringComparison.Ordinal);
        var text = app.ScreenText();
        Assert.All(AdviserWords, w => Assert.DoesNotContain(w, text, StringComparison.OrdinalIgnoreCase));
        return Flat(text);
    }

    private static string Clipboard()
    {
        using var shell = Process.Start(new ProcessStartInfo("powershell", "-NoProfile -Command \"[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw\"")
        {
            RedirectStandardOutput = true,
            UseShellExecute = false,
            StandardOutputEncoding = System.Text.Encoding.UTF8,
        })!;
        var text = shell.StandardOutput.ReadToEnd();
        shell.WaitForExit();
        return text;
    }

    private static void RunAnalysis(InstalledApp app)
    {
        app.Press("Nav-profile");
        Submit(app);
    }

    /// <summary>Sends the form as it stands; opening it again would empty it.</summary>
    private static void Submit(InstalledApp app)
    {
        app.Press("Submit");
        Assert.True(
            Retry.WhileFalse(() => app.Has("CopyReport"), TimeSpan.FromMinutes(3)).Success,
            "the report appeared: " + app.ScreenText());
    }

    private static void OpenAssumptions(InstalledApp app) =>
        app.Find("Assumptions").Patterns.ExpandCollapse.Pattern.Expand();

    /// <summary>A copied report ends with the wording for whoever wrote it: by default, no AI.</summary>
    private static void CopyHasTheDisclaimer(InstalledApp app, string? disclaimer = null)
    {
        app.Press("CopyReport");
        app.Named("Report copied, with its disclaimer.");
        Assert.EndsWith(Flat(disclaimer ?? Legal.DisclaimerWithoutAi), Flat(Clipboard()), StringComparison.Ordinal);
    }

    [Fact]
    public void TheDisclaimerIsAcknowledgedOnceBeforeAnythingElse()
    {
        IsolatedData.Fresh(IsolatedData.Nowhere);
        using (var app = InstalledApp.Launch())
        {
            var text = Check(app, "first-run");
            Assert.Contains(Flat(Legal.Disclaimer), text, StringComparison.Ordinal);
            Assert.False(app.Has("Nav-profile"), "nothing else can be opened yet");
            app.Press("Acknowledge");
            app.Find("Submit");
            Check(app, "profile");
            app.Window.Close();
            Assert.True(Retry.WhileFalse(() => app.Application.HasExited, TimeSpan.FromSeconds(30)).Success);
        }

        using var again = InstalledApp.Launch();
        again.Find("Submit");
        Assert.False(again.Has("Acknowledge"), "not asked twice");
    }

    [Fact]
    public void AnalysisHistoryAndAboutWithoutAndWithAI()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();

        RunAnalysis(app);
        var report = Check(app, "results-without-ai");
        Assert.Contains(Flat(Legal.DisclaimerWithoutAi), report, StringComparison.Ordinal);
        Assert.Contains("Suggested portfolio", report, StringComparison.Ordinal);
        Assert.Contains("Highest-scoring in this screen", report, StringComparison.Ordinal);
        // One fund's house publishes its file to be downloaded; the other's is unknown.
        Assert.Contains("Fund overlap", report, StringComparison.Ordinal);
        Assert.Contains("As on ", report, StringComparison.Ordinal);
        Assert.Contains("The app does not download this fund house's files.", report, StringComparison.Ordinal);
        Assert.Contains("INFOSYS LTD", report, StringComparison.Ordinal);
        CopyHasTheDisclaimer(app);

        // A key of the person's own: a warning about charges comes first.
        app.Press("Nav-settings");
        app.Find("Provider").AsComboBox().Select("Gemini");
        Assert.Contains("may charge you", app.Find("ChargeWarning").Name, StringComparison.Ordinal);
        app.Find("ApiKey").Focus();
        Keyboard.Type("test-key-123");
        app.Press("SaveProvider");
        app.Press(app.Named("Use it"));
        app.WaitForText("ProviderStatus", "Gemini");
        Assert.DoesNotContain("test-key-123", app.ScreenText(), StringComparison.Ordinal);
        Check(app, "settings");

        RunAnalysis(app);
        var written = Check(app, "results-with-ai");
        Assert.Contains("The target mix fits the goal.", written, StringComparison.Ordinal);
        Assert.Contains(Flat(Legal.Disclaimer), written, StringComparison.Ordinal);
        CopyHasTheDisclaimer(app, Legal.Disclaimer);

        app.Press("Nav-history");
        app.Named("Past runs");
        Check(app, "history");
        app.Press(app.Analysis());
        app.Find("CopyReport");
        Assert.Contains(Flat(Legal.Disclaimer), Check(app, "results-from-history"), StringComparison.Ordinal);

        // Connecting through OpenRouter also warns about charges first, and can be called off.
        app.Press("Nav-settings");
        app.Press("OpenRouterSignIn");
        var cancel = app.Named("Cancel");
        Assert.Contains("may charge you", app.ScreenText(), StringComparison.Ordinal);
        app.Press(cancel);

        // A saved key can be taken off this PC again.
        app.Press("RemoveKey");
        app.WaitForText("ProviderStatus", "not set up");

        app.Press("Nav-about");
        Assert.Equal(Flat(Legal.Disclaimer), Flat(app.Find("FullDisclaimer").Name));
        Check(app, "about");
    }

    private const uint MouseMoved = 0x0001;

    [DllImport("user32.dll", EntryPoint = "mouse_event")]
    private static extern void MouseEvent(uint flags, int dx, int dy, uint data, IntPtr extra);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool OpenClipboard(IntPtr owner);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool CloseClipboard();

    [Fact]
    public void AFailureInAButtonIsShownAndTheAppStays()
    {
        var folder = IsolatedData.Fresh(IsolatedData.Nowhere);
        // A folder where the acknowledgement is to be written, so writing it fails.
        var blocked = Directory.CreateDirectory(Path.Combine(folder, "acknowledged.txt"));
        using var app = InstalledApp.Launch();

        app.Press("Acknowledge");
        Assert.True(
            Retry.WhileFalse(() => app.ScreenText().Contains("Your past analyses are safe."), TimeSpan.FromSeconds(30)).Success,
            "the failure was said: " + app.ScreenText());
        Assert.False(app.Application.HasExited);

        blocked.Delete();
        app.Press("Acknowledge");
        app.Find("Submit");
    }

    [Fact]
    public void TheClipboardInUseIsSaidAndTheAppStays()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();
        RunAnalysis(app);

        // Another program holds the clipboard, as clipboard managers do.
        Assert.True(Retry.WhileFalse(() => OpenClipboard(IntPtr.Zero), TimeSpan.FromSeconds(30)).Success);
        try
        {
            app.Press("CopyReport");
            Assert.True(
                Retry.WhileFalse(() => app.ScreenText().Contains("Something went wrong"), TimeSpan.FromSeconds(30)).Success,
                "the failure was said: " + app.ScreenText());
        }
        finally
        {
            CloseClipboard();
        }

        Assert.False(app.Application.HasExited);
    }

    [Fact]
    public void AMonthlyInvestmentIsSimulatedAndWorkedBack()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();

        app.Find("StepUp").AsTextBox().Text = "99";
        app.WaitForText("FormErrors", "Enter a yearly step-up between 0 and 50 per cent");
        app.Find("StepUp").AsTextBox().Text = "10";
        app.Find("MonthlySip").AsTextBox().Text = "10000";
        app.Find("TargetAmount").AsTextBox().Text = "5000000";
        Submit(app);

        var text = Check(app, "results-with-sip");
        foreach (var expected in new[]
        {
            "Money put in", "a month, rising 10% a year", "Target ₹50,00,000.", "In half of the simulations",
            "Monthly", "₹10,000", Flat(Legal.DisclaimerWithoutAi),
        })
        {
            // The whole screen in the message: CI is the only place this runs.
            Assert.True(text.Contains(expected, StringComparison.Ordinal), $"No '{expected}' in: {text}");
        }

        CopyHasTheDisclaimer(app);
    }

    [Fact]
    public void ATargetInTodaysRupeesIsInflatedAndShownBothWays()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();

        // Inflation starts from the latest official figure; this journey types its own.
        OpenAssumptions(app);
        app.WaitForText("InflationBasis", "a year over 10 years starts from");
        app.Find("Inflation").AsTextBox().Text = "4";
        app.Find("Capital").AsTextBox().Text = "500000";
        app.Find("TargetAmount").AsTextBox().Text = "1000000";
        app.WaitForText("FutureAmount", "is worth about ₹6,75,564 in today's rupees");
        app.Find("TodaysMoney").AsCheckBox().IsChecked = true;
        app.WaitForText("FutureAmount", "is about ₹14,80,244 in 10 years");
        Submit(app);

        var text = Check(app, "results-with-inflation");
        foreach (var expected in new[]
        {
            "Target: ₹14,80,244 in 10 years is ₹10,00,000 in today's rupees", "in today's rupees · median",
            "Interest and inflation rates", "RBI repo rate", "After inflation of", "Inflation 1 point higher",
            Flat(Legal.DisclaimerWithoutAi),
        })
        {
            // The whole screen in the message: CI is the only place this runs.
            Assert.True(text.Contains(expected, StringComparison.Ordinal), $"No '{expected}' in: {text}");
        }

        CopyHasTheDisclaimer(app);
    }

    [Fact]
    public void TypedRatesAreUsedAndAnAnalysisStillRunsOffline()
    {
        var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using (var app = InstalledApp.Launch())
        {
            app.Press("Acknowledge");
            app.WaitUntilReady();
            OpenAssumptions(app);
            app.Find("Rates").Patterns.ExpandCollapse.Pattern.Expand();
            app.Find("Rate_repo").AsTextBox().Text = "6.25";
            app.Press("UseRates");
            app.WaitForText("RatesNow", "RBI repo rate: 6.25%. Typed by you");
            Submit(app);
            Assert.Contains("Typed by you", Check(app, "results-with-rates"), StringComparison.Ordinal);
        }

        // Every outside service is now out of reach.
        fakes.Dispose();
        using var again = InstalledApp.Launch();
        again.WaitUntilReady();
        again.Find("Instrument-Stocks").AsCheckBox().IsChecked = false;
        Submit(again);

        var text = Check(again, "results-offline");
        foreach (var expected in new[] { "Interest and inflation rates", "Typed by you", Flat(Legal.DisclaimerWithoutAi) })
        {
            Assert.True(text.Contains(expected, StringComparison.Ordinal), $"No '{expected}' in: {text}");
        }
    }

    [Fact]
    public void ResultsAfterTaxAndCostsStandBesideThoseBefore()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();

        OpenAssumptions(app);
        app.Find("ExitLoad").AsTextBox().Text = "9";
        app.WaitForText("FormErrors", "Enter an exit load between 0 and 5 per cent");
        app.Find("ExitLoad").AsTextBox().Text = "1";
        app.Find("TaxSlab").AsComboBox().Select("20");
        app.Find("Capital").AsTextBox().Text = "500000";
        app.Find("TargetAmount").AsTextBox().Text = "1000000";
        Submit(app);

        // The tax rules and their sources are folded away until asked for.
        foreach (var fold in app.Window.FindAllDescendants(by => by.ByAutomationId("Fold")))
        {
            fold.Patterns.ExpandCollapse.Pattern.Expand();
        }

        var text = Check(app, "results-after-tax");
        foreach (var expected in new[]
        {
            "After tax and costs, if everything is sold at the end", "Chance of reaching, before → after",
            "What yearly rebalancing costs", "Income tax slab used: 20%, as you chose.",
            "Rules for tax year 2026-27", Flat(Legal.DisclaimerWithoutAi),
        })
        {
            // The whole screen in the message: CI is the only place this runs.
            Assert.True(text.Contains(expected, StringComparison.Ordinal), $"No '{expected}' in: {text}");
        }

        CopyHasTheDisclaimer(app);
    }

    [Fact]
    public void EverySliderAnswersAWhatIfAndOpensAFullAnalysis()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();

        app.Find("Capital").AsTextBox().Text = "500000";
        app.Find("TargetAmount").AsTextBox().Text = "3000000";
        app.Find("MonthlySip").AsTextBox().Text = "10000";
        Submit(app);
        app.WaitForText("WhatIfSummary", "Typical case: ₹");

        // The monthly amount goes first, so that the step-up has something to raise.
        foreach (var (slider, position) in new[]
        {
            ("WhatIfCapital", 4), ("WhatIfSip", 5), ("WhatIfStepUp", 10), ("WhatIfYears", 6), ("WhatIfRisk", -2),
        })
        {
            var before = app.Find("WhatIfSummary").Name;
            app.Find(slider).Patterns.RangeValue.Pattern.SetValue(position);
            var changed = Retry.WhileTrue(
                () => app.Find("WhatIfSummary").Name == before, TimeSpan.FromSeconds(20)).Success;
            Assert.True(changed, $"Moving {slider} left the answer at: {before}");
        }

        var text = Check(app, "results-what-if");
        foreach (var expected in new[]
        {
            "What if?", "Starting amount: ₹", "Risk level: Ultra Conservative",
            "keeps three quarters of the equity for each level down", Flat(Legal.DisclaimerWithoutAi),
        })
        {
            // The whole screen in the message: CI is the only place this runs.
            Assert.True(text.Contains(expected, StringComparison.Ordinal), $"No '{expected}' in: {text}");
        }

        app.Press("WhatIfFull");
        // Ten years and six half-year steps.
        Assert.Equal("13", app.Find("Horizon").AsTextBox().Text);
    }

    [Fact]
    public void APlanKeepsItsCheckInsWhenTheAppIsReopened()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using (var app = InstalledApp.Launch())
        {
            app.Press("Acknowledge");
            app.WaitUntilReady();
            app.Press("Nav-plans");
            app.Find("NoPlans");

            app.Press("Nav-profile");
            app.Find("Capital").AsTextBox().Text = "500000";
            app.Find("TargetAmount").AsTextBox().Text = "900000";
            Submit(app);
            app.Find("PlanName").AsTextBox().Text = "A home";
            app.Press("SavePlan");
            app.WaitForText("PlanSummary", "Enter what your investments are worth");

            foreach (var worth in new[] { "500000", "520000" })
            {
                var before = app.Find("PlanSummary").Name;
                var entries = app.Window.FindAllDescendants(by => by.ByName("Correct")).Length;
                app.Find("EntryValue").AsTextBox().Text = worth;
                app.Find("EntryInvested").AsTextBox().Text = "500000";
                app.Press("SaveEntry");
                var added = Retry.WhileFalse(
                    () => app.Window.FindAllDescendants(by => by.ByName("Correct")).Length > entries,
                    TimeSpan.FromSeconds(30)).Success;
                Assert.True(added, $"The entry of {worth} appeared after: {before}");
            }

            app.WaitForText("PlanSummary", "Chance of reaching the target");
            var text = Check(app, "plan");
            foreach (var expected in new[] { "A home", "₹5,20,000", "Your values against the plan's range", Flat(Legal.Disclaimer) })
            {
                Assert.True(text.Contains(expected, StringComparison.Ordinal), $"No '{expected}' in: {text}");
            }

            app.Window.Close();
            Assert.True(Retry.WhileFalse(() => app.Application.HasExited, TimeSpan.FromSeconds(30)).Success);
        }

        using var again = InstalledApp.Launch();
        again.WaitUntilReady();
        again.Press("Nav-plans");
        again.Press(again.Named("Open"));
        again.WaitForText("PlanSummary", "Chance of reaching the target");
        Assert.Contains("₹5,20,000", Check(again, "plan-reopened"), StringComparison.Ordinal);
    }

    [Fact]
    public void AFundHousesFileThePersonOpensFillsInItsHoldings()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        var folder = Directory.CreateTempSubdirectory("aifrs-holdings-").FullName;
        var file = Path.Combine(folder, "portfolio.xlsx");
        InventedWorkbook(file, "Beta Flexi Cap Fund", DateOnly.FromDateTime(DateTime.UtcNow).AddDays(-1));

        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();
        RunAnalysis(app);
        // The link says in full where it goes, to a screen reader and on hover; it is not opened here.
        Assert.EndsWith("open https://www.amfiindia.com/", app.Find("OverlapLink_0").Name, StringComparison.Ordinal);
        app.Find("HoldingsPath").AsTextBox().Text = file;
        app.Press("OpenHoldings");
        // What the file holds is shown, and nothing is used yet.
        app.WaitForText("HoldingsFound", "Beta Flexi Cap Fund");
        Assert.True(app.Has("OverlapLink_0"));
        app.Press("UseHoldings");
        Assert.True(
            Retry.WhileFalse(() => app.ScreenText().Contains("from a file you opened", StringComparison.Ordinal), TimeSpan.FromMinutes(1)).Success,
            app.ScreenText());
        var report = Check(app, "results-with-opened-file");
        Assert.Contains(Flat(Legal.DisclaimerWithoutAi), report, StringComparison.Ordinal);
        Assert.False(app.Has("OverlapLink_0"), "no fund is left unknown");

        // Every house's page, without an analysis.
        app.Press("Nav-fundfiles");
        app.Find("FundFiles");
        var pages = Check(app, "fund-files");
        Assert.Contains("https://www.axismf.com/statutory-disclosures", pages, StringComparison.Ordinal);
        Assert.Contains("Beta Flexi Cap Fund, as on", pages, StringComparison.Ordinal);

        // Kept across a restart, then removed.
        app.Window.Close();
        Assert.True(Retry.WhileFalse(() => app.Application.HasExited, TimeSpan.FromSeconds(30)).Success);
        using var again = InstalledApp.Launch();
        again.WaitUntilReady();
        again.Press("Nav-fundfiles");
        again.Find("FundFiles");
        Assert.Contains("Beta Flexi Cap Fund, as on", again.ScreenText(), StringComparison.Ordinal);
        again.Press("RemoveHoldings_0");
        Assert.True(
            Retry.WhileTrue(() => again.Has("RemoveHoldings_0"), TimeSpan.FromMinutes(1)).Success,
            again.ScreenText());
        Assert.DoesNotContain("Beta Flexi Cap Fund, as on", again.ScreenText(), StringComparison.Ordinal);
        Directory.Delete(folder, recursive: true);
    }

    /// <summary>A workbook in the usual layout, with two invented holdings.</summary>
    private static void InventedWorkbook(string path, string scheme, DateOnly asOf)
    {
        string[][] rows =
        [
            [scheme],
            [$"Portfolio as on {asOf.ToString("dd-MM-yyyy", System.Globalization.CultureInfo.InvariantCulture)}"],
            ["ISIN", "Name of the Instrument", "% to NAV"],
            ["INE009A01021", "INFOSYS LTD", "30"],
            ["INE467B01029", "TCS LTD", "20"],
            ["", "Grand Total", "100"],
        ];
        var sheet = new System.Text.StringBuilder("<worksheet><sheetData>");
        var shared = new System.Text.StringBuilder("<sst>");
        var strings = 0;
        for (var r = 0; r < rows.Length; r++)
        {
            sheet.Append($"<row r=\"{r + 1}\">");
            for (var c = 0; c < rows[r].Length; c++)
            {
                if (rows[r][c].Length == 0)
                {
                    continue;
                }

                sheet.Append($"<c r=\"{(char)('A' + c)}{r + 1}\" t=\"s\"><v>{strings++}</v></c>");
                shared.Append($"<si><t>{System.Security.SecurityElement.Escape(rows[r][c])}</t></si>");
            }

            sheet.Append("</row>");
        }

        var parts = new[]
        {
            ("xl/workbook.xml", "<workbook><sheets><sheet name=\"One\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"),
            ("xl/_rels/workbook.xml.rels", "<Relationships><Relationship Id=\"rId1\" Target=\"worksheets/sheet1.xml\"/></Relationships>"),
            ("xl/worksheets/sheet1.xml", sheet + "</sheetData></worksheet>"),
            ("xl/sharedStrings.xml", shared + "</sst>"),
        };
        using var zip = System.IO.Compression.ZipFile.Open(path, System.IO.Compression.ZipArchiveMode.Create);
        foreach (var (name, content) in parts)
        {
            using var writer = new StreamWriter(zip.CreateEntry(name).Open());
            writer.Write(content);
        }
    }

    [Fact]
    public void AnImportedStatementReachesTheGoalResult()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        var folder = Directory.CreateTempSubdirectory("aifrs-cas-").FullName;
        // The writer of the invented statements is built beside the fakes.
        using (var writer = Process.Start(Path.Combine(Path.GetDirectoryName(Fakes)!, "statements.exe"), [folder]))
        {
            writer.WaitForExit();
            Assert.Equal(0, writer.ExitCode);
        }

        using (var app = InstalledApp.Launch())
        {
            app.Press("Acknowledge");
            app.WaitUntilReady();
            app.Press("Nav-portfolio");
            app.Find("NoPortfolio");
            app.Find("StatementPath").AsTextBox().Text = Path.Combine(folder, "detailed.pdf");
            app.Find("StatementPassword").Focus();
            Keyboard.Type("ABCDE1234F");
            app.Press("ReadStatement");
            app.WaitForText("ReviewTotals", "₹81,000");
            Check(app, "statement-review");
            app.Press("UseStatement");
            app.WaitForText("PortfolioSummary", "in 2 holdings");
            var text = Check(app, "portfolio");
            foreach (var expected in new[] { "Backtest of today's mix", Flat(Legal.Disclaimer) })
            {
                Assert.True(text.Contains(expected, StringComparison.Ordinal), $"No '{expected}' in: {text}");
            }

            app.Find("HeldTarget").AsTextBox().Text = "200000";
            app.WaitForText("Echo-HeldTarget", "₹2,00,000");
            app.Press("TestGoal");
            app.WaitForText("HeldGoalSummary", "Chance of reaching the target");
            Check(app, "portfolio-goal");

            app.Press("PreviewAi");
            var request = app.Find("AiRequest").AsTextBox().Text;
            Assert.DoesNotContain("ZZNAME", request, StringComparison.Ordinal);
            // The whole of what would be sent is shown, to its last figure.
            Assert.Contains("Beta Flexi Cap Fund", request, StringComparison.Ordinal);
            Assert.Contains("backtest_of_todays_mix", request, StringComparison.Ordinal);
            Assert.EndsWith("}", request.TrimEnd(), StringComparison.Ordinal);
        }

        // It is still there when the app is opened again, and can be deleted.
        using var again = InstalledApp.Launch();
        again.WaitUntilReady();
        again.Press("Nav-portfolio");
        again.WaitForText("PortfolioSummary", "in 2 holdings");
        again.Press("DeletePortfolio");
        again.Press("DeletePortfolio");
        again.Find("NoPortfolio");
        Directory.Delete(folder, recursive: true);
    }

    [Fact]
    public void APageThatCannotLoadSaysSoAndOffersToTryAgain()
    {
        IsolatedData.Fresh(IsolatedData.Nowhere);
        var engine = Path.Combine(InstalledApp.Folder, InstalledApp.BackendName + ".exe");
        InstalledApp.KillLeftovers();
        File.Move(engine, engine + ".away");
        try
        {
            using var app = InstalledApp.Launch();
            app.Press("Acknowledge");
            foreach (var page in new[] { "Nav-history", "Nav-settings" })
            {
                app.Press(page);
                Assert.Contains("not ready", app.Find("LoadError").Name, StringComparison.Ordinal);
                app.Press("TryLoadAgain");
                app.Find("TryLoadAgain");
            }

            Check(app, "page-load-failed");
        }
        finally
        {
            File.Move(engine + ".away", engine);
        }
    }

    [Fact]
    public void ARunCanBeStopped()
    {
        // A data source that takes the call and never answers keeps the run going.
        var silent = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
        silent.Start();
        try
        {
            IsolatedData.Fresh($"http://127.0.0.1:{((System.Net.IPEndPoint)silent.LocalEndpoint).Port}");
            using var app = InstalledApp.Launch();
            app.Press("Acknowledge");
            app.WaitUntilReady();
            app.Press("Submit");
            app.WaitForText("RunProgress", "Step 1 of 4");
            app.Press("CancelRun");
            app.WaitForText("RunTitle", "Analysis stopped");
            app.WaitForText("RunError", "You stopped this analysis.");
            Assert.True(app.Find("TryAgain").IsEnabled);
        }
        finally
        {
            silent.Stop();
        }
    }

    [Fact]
    public void MistakesAndAFailedRunAreExplained()
    {
        // Nothing listens here, so no data source answers.
        IsolatedData.Fresh(IsolatedData.Nowhere);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();

        var horizon = app.Find("Horizon").AsTextBox();
        horizon.Text = "99";
        app.WaitForText("FormErrors", "Enter a horizon between 0.5 and 50 years.");
        app.WaitForText("Error-Horizon", "Enter a horizon between 0.5 and 50 years.");
        // Pressing start with a mistake goes to the mistake, not to a run.
        app.Press("Submit");
        Assert.True(
            Retry.WhileFalse(() => app.Find("Horizon").Properties.HasKeyboardFocus.ValueOrDefault, TimeSpan.FromSeconds(10)).Success,
            "the field with the mistake has the focus");
        Assert.False(app.Has("RunTitle"));
        horizon.Text = "10";
        Assert.True(Retry.WhileTrue(() => app.Has("Error-Horizon"), TimeSpan.FromSeconds(10)).Success);

        app.Press("Submit");
        Assert.True(
            Retry.WhileFalse(() => app.Has("RunError"), TimeSpan.FromMinutes(3)).Success,
            "the failure was shown: " + app.ScreenText());
        Check(app, "run-failed");
        app.WaitForText("RunTitle", "Analysis stopped");
        // The same choices again, without going back to the form.
        var first = app.Find("TryAgain").Properties.RuntimeId.Value;
        app.Press("TryAgain");
        // The second run ends on a screen of its own, whose button is a different one.
        Assert.True(
            Retry.WhileFalse(
                () => app.Window.FindFirstDescendant(by => by.ByAutomationId("TryAgain")) is { } button
                    && !button.Properties.RuntimeId.Value.SequenceEqual(first),
                TimeSpan.FromMinutes(3)).Success,
            "a second run was made and failed: " + app.ScreenText());
        app.Press("Adjust");
        app.Find("Submit");

        app.Press("Nav-history");
        app.Find("Nav-history");
        Assert.True(
            Retry.WhileFalse(
                () => app.Analyses().Length == 2,
                TimeSpan.FromSeconds(20)).Success,
            "both runs are listed: " + app.ScreenText());
        app.Press(app.Analysis());
        app.Find("RunError");
        Assert.False(app.Has("RunProgress"), "a run that ended has no time so far");
        Check(app, "failed-run-from-history");
    }
}

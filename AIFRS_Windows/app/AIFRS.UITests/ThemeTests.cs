using AIFRS.Core;
using AIFRS.TestSupport;
using FlaUI.Core.AutomationElements;
using FlaUI.Core.Capturing;
using Microsoft.Win32;

namespace AIFRS.UITests;

public partial class JourneyTests
{
    private const string Personalise = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

    /// <summary>How light the window is, from 0 to 255, over a patch at the right of the page.</summary>
    private static double Lightness(InstalledApp app)
    {
        using var shot = Capture.Element(app.Window);
        var total = 0.0;
        for (var i = 0; i < 100; i++)
        {
            var pixel = shot.Bitmap.GetPixel(shot.Bitmap.Width - 12 - (i % 10), (shot.Bitmap.Height / 2) + (i / 10));
            total += (0.2126 * pixel.R) + (0.7152 * pixel.G) + (0.0722 * pixel.B);
        }

        return total / 100;
    }

    /// <summary>The app follows Windows' choice of light or dark. The main screens of each are pictured
    /// into the build's log, small and maximised.</summary>
    [Theory]
    [InlineData("light", 1)]
    [InlineData("dark", 0)]
    public void TheScreensFollowWindowsIntoLightAndDark(string theme, int light)
    {
        InTheme(light, () =>
        {
            using var fakes = new FakeServices(Fakes);
            IsolatedData.Fresh(fakes.Address);
            using var app = InstalledApp.Launch();
            Maximise(app);
            InstalledApp.Shot(app, $"{theme}-first-run");
            app.Press("Acknowledge");
            app.WaitUntilReady();
            var seen = Lightness(app);
            Assert.True(light == 1 ? seen > 180 : seen < 90, $"{theme} is {seen:0} light");

            RunAnalysis(app);
            foreach (var (size, set) in new (string, Action)[]
            {
                ("small", () => Resize(app, 1000, 700)),
                ("maximised", () => Maximise(app)),
            })
            {
                app.Press("Nav-history");
                app.Press(app.Analysis());
                app.Find("CopyReport");
                set();
                Thread.Sleep(1500);
                InstalledApp.Shot(app, $"{theme}-results-{size}");
                // The jump row takes a person to a section.
                app.Press("Jump-1");
                Thread.Sleep(800);
                InstalledApp.Shot(app, $"{theme}-results-section-{size}");
                foreach (var screen in new[] { "profile", "history", "portfolio", "settings" })
                {
                    app.Press("Nav-" + screen);
                    Thread.Sleep(1200);
                    InstalledApp.Shot(app, $"{theme}-{screen}-{size}");
                }
            }
        });
    }

    /// <summary>Pictures of the two warnings a person must not miss: a portfolio that is all gold,
    /// and one with a part left not invested.</summary>
    [Theory]
    [InlineData("light", 1)]
    [InlineData("dark", 0)]
    public void GoldAloneAndMoneyNotInvestedAreShownWithThePortfolio(string theme, int light) =>
        InTheme(light, () =>
        {
            Environment.SetEnvironmentVariable("AIFRS_FAKES_POOR_GOLD", "1");
            try
            {
                using var fakes = new FakeServices(Fakes);
                IsolatedData.Fresh(fakes.Address);
                using var app = InstalledApp.Launch();
                Maximise(app);
                app.Press("Acknowledge");
                app.WaitUntilReady();

                app.Find("Instrument-Stocks").AsCheckBox().IsChecked = false;
                app.Find("Instrument-Mutual Funds/ETFs").AsCheckBox().IsChecked = false;
                app.Find("Capital").AsTextBox().Text = "500000";
                Submit(app);
                Shows(app, "Everything in this portfolio is in one asset: gold.");
                Shows(app, "Tick Mutual Funds/ETFs");
                ShowPortfolio(app);
                InstalledApp.Shot(app, $"{theme}-all-gold");

                app.Press("Nav-profile");
                app.Find("Instrument-Stocks").AsCheckBox().IsChecked = true;
                app.Find("Horizon").AsTextBox().Text = "8";
                app.Find("TargetAmount").AsTextBox().Text = "600000";
                Submit(app);
                Shows(app, "Not invested");
                ShowPortfolio(app);
                InstalledApp.Shot(app, $"{theme}-not-invested");
            }
            finally
            {
                Environment.SetEnvironmentVariable("AIFRS_FAKES_POOR_GOLD", null);
            }
        });

    private static void ShowPortfolio(InstalledApp app)
    {
        Click(app.Named("Go to " + Results.PortfolioTitle));
        Thread.Sleep(800);
    }

    /// <summary>Runs with Windows set to light or dark, and puts its setting back.</summary>
    private static void InTheme(int light, Action journey)
    {
        using var key = Registry.CurrentUser.CreateSubKey(Personalise);
        var was = key.GetValue("AppsUseLightTheme");
        key.SetValue("AppsUseLightTheme", light, RegistryValueKind.DWord);
        try
        {
            journey();
        }
        finally
        {
            if (was is null)
            {
                key.DeleteValue("AppsUseLightTheme", throwOnMissingValue: false);
            }
            else
            {
                key.SetValue("AppsUseLightTheme", was, RegistryValueKind.DWord);
            }
        }
    }
}

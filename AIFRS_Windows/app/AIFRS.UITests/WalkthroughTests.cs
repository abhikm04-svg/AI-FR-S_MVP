using AIFRS.Core;
using AIFRS.TestSupport;
using FlaUI.Core.AutomationElements;
using FlaUI.Core.Definitions;
using FlaUI.Core.Input;
using FlaUI.Core.Tools;
using FlaUI.Core.WindowsAPI;

namespace AIFRS.UITests;

public partial class JourneyTests
{
    private static int _step;

    /// <summary>A numbered picture of where the walk has got to.</summary>
    private static void Step(InstalledApp app, string name)
    {
        Thread.Sleep(400);
        InstalledApp.Shot(app, $"walk-{++_step:00}-{name}");
    }

    /// <summary>With the mouse, after bringing the control into view as a person would by scrolling.</summary>
    private static void Click(AutomationElement element)
    {
        element.Patterns.ScrollItem.PatternOrDefault?.ScrollIntoView();
        if (element.IsOffscreen)
        {
            element.Focus();
        }

        Thread.Sleep(150);
        element.Click();
    }

    private static void Click(InstalledApp app, string id) => Click(app.Find(id));

    /// <summary>Clicks into a box and types over whatever it holds.</summary>
    private static void TypeInto(InstalledApp app, string id, string text)
    {
        Click(app, id);
        Keyboard.TypeSimultaneously(VirtualKeyShort.CONTROL, VirtualKeyShort.KEY_A);
        if (text.Length == 0)
        {
            Keyboard.Type(VirtualKeyShort.DELETE);
        }
        else
        {
            Keyboard.Type(text);
        }
    }

    private static void Choose(InstalledApp app, string id, string item)
    {
        Click(app, id);
        var found = Retry.WhileNull(
            () => app.Window.FindFirstDescendant(by => by.ByName(item).And(by.ByControlType(ControlType.ListItem))),
            TimeSpan.FromSeconds(10)).Result;
        Assert.True(found is not null, $"'{item}' is offered in {id}: {app.ScreenText()}");
        Click(found);
    }

    private static void Shows(InstalledApp app, string words) =>
        Assert.True(
            Retry.WhileFalse(() => app.ScreenText().Contains(words, StringComparison.Ordinal), TimeSpan.FromSeconds(30)).Success,
            $"No '{words}' in: {app.ScreenText()}");

    /// <summary>Pictures of the portfolio with amounts and names as long as real ones get.</summary>
    [Fact]
    public void LongNamesAndAmountsFitTheSuggestedPortfolio()
    {
        Environment.SetEnvironmentVariable("AIFRS_FAKES_LONG_NAMES", "1");
        try
        {
            using var fakes = new FakeServices(Fakes);
            IsolatedData.Fresh(fakes.Address);
            using var app = InstalledApp.Launch();
            app.Press("Acknowledge");
            app.WaitUntilReady();
            app.Find("Capital").AsTextBox().Text = "1000000";
            app.Find("MonthlySip").AsTextBox().Text = "30000";
            Submit(app);
            foreach (var (name, width, height) in new[] { ("narrow", 1000, 700), ("wide", 1800, 1000) })
            {
                Resize(app, width, height);
                Thread.Sleep(700);
                InstalledApp.Shot(app, "long-names-" + name);
            }

            Assert.Contains("Opportunities Advantage", app.ScreenText(), StringComparison.Ordinal);
        }
        finally
        {
            Environment.SetEnvironmentVariable("AIFRS_FAKES_LONG_NAMES", null);
        }
    }

    [Fact]
    public void AFirstTimeUserCanFindTheirWayThroughEveryScreen()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        _step = 0;

        // The first screen, answered with the keyboard alone.
        app.Find("FirstRunDisclaimer");
        Step(app, "first-screen");
        // Keys go to whichever window is in front.
        app.Window.SetForeground();
        var accept = app.Find("Acknowledge");
        accept.Focus();
        Assert.True(
            Retry.WhileFalse(() => accept.Properties.HasKeyboardFocus.ValueOrDefault, TimeSpan.FromSeconds(10)).Success,
            "the button takes the keyboard");
        // Down and up again: Press alone leaves the key held.
        Keyboard.Type(VirtualKeyShort.ENTER);
        Assert.True(
            Retry.WhileTrue(() => app.Has("FirstRunDisclaimer"), TimeSpan.FromSeconds(30)).Success,
            "Enter answers the first screen");
        app.WaitUntilReady();
        app.Find("Submit");
        Step(app, "goal-form");
        // The folded line names the rate the run will use, without the fold being opened.
        if (!Retry.WhileFalse(
                () => app.Find("Assumptions").Name.Contains("4.43%", StringComparison.Ordinal),
                TimeSpan.FromSeconds(30)).Success)
        {
            var said = app.Find("Assumptions").Name;
            app.Find("Assumptions").Patterns.ExpandCollapse.Pattern.Expand();
            Thread.Sleep(1000);
            Assert.Fail($"the folded line reads '{said}'; opened: {app.ScreenText()}");
        }

        Choose(app, "Goal", ProfileForm.GoalOptions.First(g => g.Value == "retirement").Label);
        TypeInto(app, "Horizon", "25");
        TypeInto(app, "Capital", "1000000");
        TypeInto(app, "TargetAmount", "50000000");
        app.WaitForText("Echo-TargetAmount", "₹5,00,00,000");
        TypeInto(app, "MonthlySip", "30000");
        Step(app, "goal-filled");
        Choose(app, "Risk", "Aggressive");
        Step(app, "risk-changed");

        Click(app, "Submit");
        Step(app, "progress");
        Assert.True(
            Retry.WhileFalse(() => app.Has("CopyReport"), TimeSpan.FromMinutes(3)).Success,
            "the report appeared: " + app.ScreenText());
        // What matters most is there without scrolling.
        // A holding's own row: the panel around them is not something automation can see.
        Assert.False(app.Find("SuggestedHolding").IsOffscreen, "the suggested portfolio is in view");
        Shows(app, Results.PortfolioTitle);
        Step(app, "results-top");

        // By each link's full name: the menu has a "Portfolio" of its own.
        foreach (var (label, heading) in new[]
        {
            ("Backtest", "Backtest: portfolio and benchmark"), ("Portfolio", Results.PortfolioTitle),
        })
        {
            Click(app.Named("Go to " + heading));
            Assert.True(
                Retry.WhileTrue(() => app.Named(heading).IsOffscreen, TimeSpan.FromSeconds(10)).Success,
                $"the link '{label}' brings '{heading}' into view");
            Step(app, "jump-" + label.ToLowerInvariant());
        }

        Click(app.Named("Go to Backtest: portfolio and benchmark"));
        var chart = app.Find("Chart");
        chart.Patterns.ScrollItem.PatternOrDefault?.ScrollIntoView();
        Thread.Sleep(500);
        var read = Retry.WhileFalse(
            () =>
            {
                var box = app.Find("Chart").BoundingRectangle;
                Mouse.Position = new System.Drawing.Point(box.Left + (box.Width / 3), box.Top + Math.Min(60, box.Height / 2));
                MouseEvent(MouseMoved, 4, 0, 0, IntPtr.Zero);
                Thread.Sleep(200);
                return app.Has("ChartReadOut");
            },
            TimeSpan.FromSeconds(30)).Success;
        Step(app, "chart-hover");
        Assert.True(read, "pointing at the chart shows its values: " + app.Find("Chart").BoundingRectangle);

        app.WaitForText("WhatIfSummary", "Typical case: ₹");
        var answer = app.Find("WhatIfSummary").Name;
        app.Find("WhatIfYears").Focus();
        Keyboard.Type(VirtualKeyShort.RIGHT);
        Assert.True(
            Retry.WhileTrue(() => app.Find("WhatIfSummary").Name == answer, TimeSpan.FromSeconds(20)).Success,
            "a longer horizon changes the answer");
        // The picture is of the sliders, so the page is wheeled until they are on it.
        for (var turn = 0; turn < 40 && app.Find("WhatIfYears").IsOffscreen; turn++)
        {
            Mouse.Scroll(-3);
            Thread.Sleep(150);
        }

        Assert.False(app.Find("WhatIfYears").IsOffscreen, "the sliders are on screen");
        Step(app, "what-if");

        TypeInto(app, "PlanName", "My retirement");
        Click(app, "SavePlan");
        app.WaitForText("PlanSummary", "Enter what your investments are worth");
        Assert.True(app.Find("Nav-plans").Patterns.SelectionItem.Pattern.IsSelected.Value, "the menu marks Plans");
        Step(app, "plan-saved");
        TypeInto(app, "EntryValue", "1200000");
        app.WaitForText("Echo-EntryValue", "₹12,00,000");

        Click(app, "Nav-history");
        app.Analysis();
        Shows(app, "Completed");
        Step(app, "history");

        Click(app, "Nav-portfolio");
        app.Find("NoPortfolio");
        Step(app, "portfolio");

        Click(app, "Nav-fundfiles");
        app.Find("FundFiles");
        Step(app, "fund-files");
        TypeInto(app, "HouseSearch", "axis");
        Shows(app, "Axis");
        Step(app, "fund-files-search");

        Click(app, "Nav-settings");
        app.Find("ProviderStatus");
        Step(app, "settings");

        // Two mistakes, each said under its own field, and put right.
        Click(app, "Nav-profile");
        Assert.Equal("1000000", app.Find("Capital").AsTextBox().Text);
        TypeInto(app, "Horizon", "");
        app.WaitForText("Error-Horizon", "Enter a horizon between 0.5 and 50 years.");
        Step(app, "mistake-empty");
        TypeInto(app, "Horizon", "25");
        TypeInto(app, "Capital", "-5");
        app.WaitForText("Error-Capital", "greater than zero");
        Click(app, "Submit");
        Assert.True(
            Retry.WhileFalse(() => app.Find("Capital").Properties.HasKeyboardFocus.ValueOrDefault, TimeSpan.FromSeconds(10)).Success,
            "pressing start goes to the mistake");
        Step(app, "mistake-impossible");
        TypeInto(app, "Capital", "1000000");
        Assert.True(Retry.WhileTrue(() => app.Has("Error-Capital"), TimeSpan.FromSeconds(10)).Success);
        Step(app, "recovered");
        Click(app, "Submit");
        Assert.True(
            Retry.WhileFalse(() => app.Has("CopyReport"), TimeSpan.FromMinutes(3)).Success,
            "the second report appeared: " + app.ScreenText());
        Step(app, "results-again");
    }
}

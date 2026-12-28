using AIFRS.TestSupport;
using FlaUI.Core.AutomationElements;
using FlaUI.Core.Definitions;
using FlaUI.Core.Input;
using FlaUI.Core.Tools;
using FlaUI.Core.WindowsAPI;

namespace AIFRS.UITests;

public partial class JourneyTests
{
    private static readonly string[] Screens = ["profile", "history", "plans", "portfolio", "fundfiles", "settings", "about"];

    private static void Resize(InstalledApp app, int width, int height)
    {
        app.Window.Patterns.Window.Pattern.SetWindowVisualState(WindowVisualState.Normal);
        app.Window.Patterns.Transform.Pattern.Move(0, 0);
        app.Window.Patterns.Transform.Pattern.Resize(width, height);
        Thread.Sleep(800);
    }

    private static void Maximise(InstalledApp app)
    {
        app.Window.Patterns.Window.Pattern.SetWindowVisualState(WindowVisualState.Maximized);
        Thread.Sleep(800);
    }

    private static AutomationElement? Page(InstalledApp app) =>
        app.Window.FindFirstDescendant(by => by.ByAutomationId("Page"));

    /// <summary>Adds what reaches past the window's sides, leaving out what a sideways scroller holds.</summary>
    private static void Outside(AutomationElement element, System.Drawing.Rectangle window, List<string> found)
    {
        foreach (var child in element.FindAllChildren())
        {
            var box = child.BoundingRectangle;
            if (box.Width > 0 && box.Height > 0 && (box.Left < window.Left - 2 || box.Right > window.Right + 2))
            {
                found.Add($"{child.Properties.ControlType.ValueOrDefault} '{child.Properties.Name.ValueOrDefault}' "
                    + $"{child.Properties.AutomationId.ValueOrDefault} at {box.Left}..{box.Right}, window {window.Left}..{window.Right}");
            }

            if (child.Patterns.Scroll.PatternOrDefault is not { HorizontallyScrollable.Value: true })
            {
                Outside(child, window, found);
            }
        }
    }

    private static readonly ControlType[] Controls =
    [
        ControlType.Button, ControlType.Edit, ControlType.ComboBox, ControlType.CheckBox, ControlType.Hyperlink,
        ControlType.Slider, ControlType.Text, ControlType.Custom,
    ];

    /// <summary>A page keeps a margin of 32 at its right side. UI Automation trims what is cut off to
    /// what shows, so anything that reaches into the margin has run out of room.</summary>
    private static void PastTheMargin(AutomationElement element, System.Drawing.Rectangle view, List<string> found)
    {
        foreach (var child in element.FindAllChildren())
        {
            var type = child.Properties.ControlType.ValueOrDefault;
            if (type == ControlType.ScrollBar || child.Patterns.Scroll.PatternOrDefault is { HorizontallyScrollable.Value: true })
            {
                continue;
            }

            var box = child.BoundingRectangle;
            if (Controls.Contains(type) && box.Width > 0 && box.Height > 0 && box.Right > view.Right - 16)
            {
                found.Add($"{type} '{child.Properties.Name.ValueOrDefault}' {child.Properties.AutomationId.ValueOrDefault} "
                    + $"ends at {box.Right}, the page at {view.Right}");
            }

            PastTheMargin(child, view, found);
        }
    }

    /// <summary>A button is as wide as its label. One narrower than it is in a maximised window is cut
    /// off, even where UI Automation reports only what shows of it.</summary>
    private static void SameWidths(
        InstalledApp app, string screen, string where, Dictionary<string, int> widest, List<string> found)
    {
        if (Page(app) is not { } page)
        {
            return;
        }

        foreach (var button in page.FindAllDescendants(by => by.ByControlType(ControlType.Button)))
        {
            var id = button.Properties.AutomationId.ValueOrDefault;
            var box = button.BoundingRectangle;
            // An expander's heading and a past analysis's row stretch with the page; a button
            // scrolled out of sight has no size.
            if (string.IsNullOrEmpty(id) || id.StartsWith("View-", StringComparison.Ordinal)
                || button.Patterns.ExpandCollapse.IsSupported || box.Width <= 0 || box.Height <= 0)
            {
                continue;
            }

            var key = $"{screen}/{id}";
            if (where.EndsWith("maximised", StringComparison.Ordinal))
            {
                widest[key] = Math.Max(box.Width, widest.GetValueOrDefault(key));
            }
            else if (widest.TryGetValue(key, out var whole) && box.Width < whole - 2)
            {
                found.Add($"{where}: button {id} is {box.Width} wide, {whole} when maximised");
            }
        }
    }

    /// <summary>A box with nothing to its left on its line starts at the page's left or lines up with
    /// others, as in a second column. It is not adrift on its own.</summary>
    private static void AtTheLeft(AutomationElement page, List<string> found)
    {
        var all = page.FindAllDescendants()
            .Where(e => Controls.Contains(e.Properties.ControlType.ValueOrDefault))
            .Select(e => (Element: e, Box: e.BoundingRectangle))
            .Where(e => e.Box.Width > 0 && e.Box.Height > 0)
            .ToList();
        var view = page.BoundingRectangle;
        foreach (var (element, box) in all)
        {
            var type = element.Properties.ControlType.ValueOrDefault;
            if (type is ControlType.Edit or ControlType.ComboBox or ControlType.Slider
                && box.Left > view.Left + 96
                && !all.Any(o => o.Box.Right <= box.Left && o.Box.Top < box.Bottom && o.Box.Bottom > box.Top)
                && !all.Any(o => !o.Element.Equals(element) && Math.Abs(o.Box.Left - box.Left) <= 2
                    && o.Element.Properties.ControlType.ValueOrDefault != ControlType.Text))
            {
                found.Add($"{type} {element.Properties.AutomationId.ValueOrDefault} stands alone at {box.Left}, the page starts at {view.Left}");
            }
        }
    }

    /// <summary>Checks the screen from its top to its bottom.</summary>
    private static void Fits(
        InstalledApp app, string where, List<string> found, string screen = "", Dictionary<string, int>? widest = null)
    {
        var page = Page(app);
        if (page is null)
        {
            found.Add($"{where}: no page");
        }

        // A short page does not scroll, and is checked once.
        var scroll = page?.Patterns.Scroll.PatternOrDefault is { VerticallyScrollable.Value: true } scrolls ? scrolls : null;
        for (var percent = 0; percent <= 100; percent += scroll is null ? 101 : 25)
        {
            scroll?.SetScrollPercent(-1, percent);
            Thread.Sleep(200);
            var here = new List<string>();
            Outside(app.Window, app.Window.BoundingRectangle, here);
            if (page is not null)
            {
                PastTheMargin(page, page.BoundingRectangle, here);
                AtTheLeft(page, here);
            }
            found.AddRange(here.Select(h => $"{where}: {h}"));
            if (widest is not null)
            {
                SameWidths(app, screen, where, widest, found);
            }
        }

        scroll?.SetScrollPercent(-1, 0);
        Thread.Sleep(200);
    }

    /// <summary>The sizes are what a 1920 by 1080 screen leaves at 175% and 125% scaling, a small
    /// window, and maximised then restored.</summary>
    [Fact]
    public void NothingReachesPastTheWindowAtAnySize()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        Resize(app, 1100, 620);
        var found = new List<string>();
        app.Find("Acknowledge");
        Fits(app, "first run", found);
        app.Press("Acknowledge");
        app.WaitUntilReady();
        RunAnalysis(app);

        var widest = new Dictionary<string, int>(StringComparer.Ordinal);
        foreach (var (size, set) in new (string, Action)[]
        {
            // First, so that each button's whole width is known.
            ("maximised", () => Maximise(app)),
            ("1000x700", () => Resize(app, 1000, 700)),
            ("1536x830", () => Resize(app, 1536, 830)),
            ("maximised again", () => Maximise(app)),
            ("restored", () => app.Window.Patterns.Window.Pattern.SetWindowVisualState(WindowVisualState.Normal)),
            ("1100x620", () => Resize(app, 1100, 620)),
        })
        {
            set();
            Thread.Sleep(800);
            // The results first: they are open from the analysis, or are opened from History.
            if (!app.Has("CopyReport"))
            {
                app.Press("Nav-history");
                app.Press(app.Analysis());
                app.Find("CopyReport");
                Thread.Sleep(1500);
            }

            InstalledApp.Shot(app, $"results-{size}");
            Fits(app, $"results at {size}", found, "results", widest);
            foreach (var screen in Screens)
            {
                app.Press("Nav-" + screen);
                Thread.Sleep(1000);
                if (size is "maximised" or "1000x700")
                {
                    InstalledApp.Shot(app, $"{screen}-{size}");
                }

                Fits(app, $"{screen} at {size}", found, screen, widest);
            }
        }

        Assert.True(found.Count == 0, string.Join("\n", found.Distinct().Take(40)));
    }

    [Fact]
    public void TheProgressPageFollowsTheWindowAndTheMenuCollapsesToIcons()
    {
        // Nothing listens here, so the run fails and its page stays open.
        IsolatedData.Fresh(IsolatedData.Nowhere);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();
        Resize(app, 1000, 700);
        app.Press("Submit");
        Assert.True(Retry.WhileFalse(() => app.Has("RunError"), TimeSpan.FromMinutes(3)).Success, app.ScreenText());

        var found = new List<string>();
        Maximise(app);
        InstalledApp.Shot(app, "progress-maximised");
        Fits(app, "progress, maximised while open", found);
        // The page is too short to scroll, so its left edge is where the menu ends.
        var menu = app.Find("Nav-history").BoundingRectangle;
        var error = app.Find("RunError").BoundingRectangle;
        Assert.True(error.Left < menu.Right + 64, $"the page starts at the left: {error}, the menu ends at {menu.Right}");
        app.Window.Patterns.Window.Pattern.SetWindowVisualState(WindowVisualState.Normal);
        Thread.Sleep(800);
        Fits(app, "progress, restored while open", found);
        Assert.True(found.Count == 0, string.Join("\n", found.Distinct().Take(40)));

        var before = app.Find("Nav-history").BoundingRectangle.Width;
        app.Press("TogglePaneButton");
        Thread.Sleep(800);
        InstalledApp.Shot(app, "menu-collapsed");
        Assert.True(app.Find("Nav-history").BoundingRectangle.Width < before / 2, "the menu is icons only");
    }

    [Fact]
    public void AChartSaysItsValuesBesideThePointerAndByKeyboard()
    {
        using var fakes = new FakeServices(Fakes);
        IsolatedData.Fresh(fakes.Address);
        using var app = InstalledApp.Launch();
        app.Press("Acknowledge");
        app.WaitUntilReady();
        RunAnalysis(app);
        Maximise(app);
        app.Window.SetForeground();

        var page = Page(app) ?? throw new InvalidOperationException("No page.");
        var view = page.BoundingRectangle;
        // UI Automation trims a rectangle to what shows, so only a chart of its full height is whole.
        bool Whole(string id = "Chart")
        {
            var box = app.Find(id).BoundingRectangle;
            return box.Height >= 330 && box.Top >= view.Top && box.Bottom <= view.Bottom;
        }

        // The first place where the whole chart shows, which is with it low on the screen.
        for (var percent = 0.0; percent <= 100 && !Whole(); percent += 1)
        {
            page.Patterns.Scroll.Pattern.SetScrollPercent(-1, percent);
            Thread.Sleep(80);
        }

        Assert.True(Whole(), $"the chart can be seen whole: {app.Find("Chart").BoundingRectangle} in {view}");
        var chart = app.Find("Chart").BoundingRectangle;
        // A page is no wider than is comfortably read (1160 at this scale), and a chart fills it.
        Assert.True(chart.Width >= Math.Min(view.Width, 1160) - 96, $"the chart uses the width: {chart} in {view}");

        var target = new System.Drawing.Point(chart.Left + (chart.Width / 3), chart.Top + 60);
        var read = Retry.WhileFalse(
            () =>
            {
                Mouse.Position = target;
                for (var step = 0; step < 6; step++)
                {
                    MouseEvent(MouseMoved, step % 2 == 0 ? 8 : -8, 0, 0, IntPtr.Zero);
                    Thread.Sleep(50);
                }

                return app.Has("ChartReadOut")
                    && app.Find("ChartReadOut").Name.Contains("Illustrative portfolio:", StringComparison.Ordinal);
            },
            TimeSpan.FromSeconds(30)).Success;
        InstalledApp.Shot(app, "chart-hover");
        Assert.True(read, $"the values show: pointer {target}, chart {chart}, under it {app.Under(target)}");
        var tip = app.Find("ChartReadOut").BoundingRectangle;
        Assert.True(tip.Height > 0 && chart.Contains(tip), $"the values are inside the chart: {tip} in {chart}");
        Assert.True(Math.Abs(tip.Left - target.X) < tip.Width + 40, $"and beside the pointer: {tip}, {target}");

        var pointed = app.Find("ChartReadOut").Name;
        app.Find("Chart").Focus();
        Keyboard.Press(VirtualKeyShort.RIGHT);
        Assert.True(
            Retry.WhileFalse(() => app.Find("ChartReadOut").Name != pointed, TimeSpan.FromSeconds(10)).Success,
            "the right arrow moves to the next date");
        Keyboard.Press(VirtualKeyShort.ESCAPE);
        Assert.True(Retry.WhileTrue(() => app.Has("ChartReadOut"), TimeSpan.FromSeconds(10)).Success, "escape hides it");

        for (var percent = 0.0; percent <= 100 && !Whole("Scatter"); percent += 1)
        {
            page.Patterns.Scroll.Pattern.SetScrollPercent(-1, percent);
            Thread.Sleep(80);
        }

        Assert.True(Whole("Scatter"), $"the scatter can be seen whole: {app.Find("Scatter").BoundingRectangle} in {view}");
        // With the mouse: the first dot's number is beside its dot, on one of four sides.
        var one = app.Find("Scatter").FindFirstDescendant(by => by.ByName("1"))?.BoundingRectangle
            ?? throw new InvalidOperationException("The first dot's number is not there: " + app.ScreenText());
        var (middle, height) = (one.Left + (one.Width / 2), one.Top + (one.Height / 2));
        System.Drawing.Point[] beside =
            [new(one.Left - 6, height), new(one.Right + 6, height), new(middle, one.Bottom + 6), new(middle, one.Top - 6)];
        var tries = 0;
        var onDot = Retry.WhileFalse(
            () =>
            {
                Mouse.Position = beside[tries++ % beside.Length];
                MouseEvent(MouseMoved, 1, 0, 0, IntPtr.Zero);
                Thread.Sleep(150);
                return app.Has("ScatterReadOut");
            },
            TimeSpan.FromSeconds(30)).Success;
        InstalledApp.Shot(app, "scatter-hover");
        Assert.True(onDot, $"pointing at a dot shows its values: beside {one}");

        app.Find("Scatter").Focus();
        Keyboard.Press(VirtualKeyShort.RIGHT);
        Assert.Contains("volatility", app.Find("ScatterReadOut").Name, StringComparison.Ordinal);
        InstalledApp.Shot(app, "scatter-keyboard");
    }
}

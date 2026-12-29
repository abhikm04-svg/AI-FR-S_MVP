namespace AIFRS.Core.Tests;

public sealed class PlansTests(Engine engine) : IClassFixture<Engine>
{
    private static readonly string Today = DateTime.Now.ToString("yyyy-MM-dd", System.Globalization.CultureInfo.InvariantCulture);

    [Fact]
    public async Task A_plan_is_saved_checked_corrected_and_deleted()
    {
        var api = engine.Api;
        await api.ChangeSettings("");
        var form = new ProfileForm { Capital = "500000", TargetAmount = "900000", MonthlySip = "1000", StepUp = "5" };
        var session = await api.CreateSession(form.Request());
        await api.Run(session);
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(120));
        await foreach (var _ in api.Watch(session, limit.Token))
        {
        }

        var id = await api.SavePlan(session, "A home");
        var plan = await api.Plan(id);
        Assert.Equal(("A home", Today, 1000d, 5d, 120), (plan.Name, plan.Start, plan.MonthlySip, plan.StepUpPct, plan.Range.Count));
        Assert.Null(plan.Standing);
        Assert.StartsWith("Enter what your investments are worth", Plans.Summary(plan), StringComparison.Ordinal);
        Assert.DoesNotContain(Plans.Build(plan).OfType<Table>(), t => t.Headers[0] == "Date");

        plan = await api.PutEntry(id, null, Plans.Entry(Today, "5,01,000", "501000").Entry!);
        Assert.Contains("Chance of reaching the target", Plans.Summary(plan), StringComparison.Ordinal);
        Assert.Contains("10 years left from that date", Plans.Summary(plan), StringComparison.Ordinal);
        var entry = plan.Entries.Single();
        plan = await api.PutEntry(id, entry.Id, new(Today, 510000, 500000));
        Assert.Equal(510000, plan.Entries.Single().Value);

        var blocks = Plans.Build(plan);
        Assert.Contains(blocks, b => b is Note { Text: var t } && t == Legal.Disclaimer);
        Assert.Contains(blocks, b => b is Note { Text: var t } && t.Contains("5 percentage points", StringComparison.Ordinal));
        var chart = blocks.OfType<LineChart>().Single();
        Assert.Equal(["Good", "Typical", "Poor", "Your values"], chart.Series.Select(s => s.Name));
        // One entry is one marked point; a line through it alone would not show.
        var marked = Charts.Lines(chart.Series, 100, 50, chart.Dotted).Lines.Single(l => l.Dotted);
        Assert.Equal(("Your values", 1), (marked.Name, marked.Points.Count));
        var tables = blocks.OfType<Table>().Where(t => t.Headers.Count == 4).ToList();
        Assert.Equal(10, tables[0].Rows.Count);
        Assert.Equal([Format.Day(Today), "₹5,10,000", "₹5,00,000", "₹10,000"], tables[1].Rows.Single());

        var list = await api.Plans();
        Assert.True(list.Reminders);
        var listed = list.Plans.Single(p => p.Id == id);
        Assert.Equal((Today, false, plan.GoalDate), (listed.LastEntry, listed.Due, listed.GoalDate));
        await api.SetReminders(false);
        Assert.False((await api.Plans()).Reminders);
        await api.SetReminders(true);

        Assert.Empty((await api.DeleteEntry(id, entry.Id)).Entries);
        await api.DeletePlan(id);
        await Assert.ThrowsAsync<ApiException>(() => api.Plan(id));
        await Assert.ThrowsAsync<ApiException>(() => api.SavePlan(session, " "));
    }

    [Fact]
    public void Each_standing_reads_as_a_report_not_as_advice()
    {
        Plan With(string status, double? chance) => new() { Standing = new(status, chance, 1.5, "2027-01-31") };
        Assert.Equal(
            "Behind. Chance of reaching the target from the value of 31 Jan 2027: 40% before tax and costs, with 1.5 years left from that date.",
            Plans.Summary(With("behind", 0.4)));
        Assert.StartsWith("Ahead. ", Plans.Summary(With("ahead", 0.9)), StringComparison.Ordinal);
        Assert.StartsWith("On track. ", Plans.Summary(With("on_track", 0.5)), StringComparison.Ordinal);
        Assert.Equal("Goal date reached: target met, judged by the value of 31 Jan 2027.", Plans.Summary(With("met", null)));
        Assert.StartsWith("Goal date reached: target not met", Plans.Summary(With("not_met", null)), StringComparison.Ordinal);
        Assert.StartsWith(
            "The goal date has passed. The last value entered is from 31 Jan 2027",
            Plans.Summary(With("passed", null)), StringComparison.Ordinal);
        Assert.Equal("unheard", Plans.Status("unheard"));
    }

    [Fact]
    public void A_reminder_names_the_plans_that_are_due()
    {
        PlanListed Listed(string name, bool due) => new(name, name, "2026-01-01", "2030-01-01", null, due);
        Assert.Null(Plans.Reminder(new([Listed("Home", false)], true)));
        Assert.Equal(
            "A check-in is due for: Home, Car. Open Plans to record what your investments are worth.",
            Plans.Reminder(new([Listed("Home", true), Listed("Boat", false), Listed("Car", true)], true)));
    }

    [Fact]
    public void A_typed_entry_is_read_or_explained()
    {
        Assert.Equal(new EntryValues("2027-03-31", 100000, 90000), Plans.Entry(" 2027-03-31 ", "1,00,000", "90000").Entry);
        Assert.Contains("like 31 Mar 2027", Plans.Entry("31/03/2027", "1", "1").Error, StringComparison.Ordinal);
        Assert.Equal("2027-03-31", Plans.Entry("31 Mar 2027", "1", "1").Entry!.Date);
        Assert.Contains("in rupees", Plans.Entry("2027-03-31", "", "1").Error, StringComparison.Ordinal);
        Assert.Contains("in rupees", Plans.Entry("2027-03-31", "1", "lots").Error, StringComparison.Ordinal);
    }
}

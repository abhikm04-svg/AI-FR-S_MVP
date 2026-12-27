namespace AIFRS.Core.Tests;

public sealed class SipTests
{
    private static List<Block> Screen(GoalOutcome outcome) =>
        [.. Results.Build(new SessionDetail { Backtest = new() { GoalOutcome = outcome } }, null)];

    private static string Words(List<Block> blocks) => string.Join(
        "\n",
        blocks.Select(b => b switch
        {
            Note n => n.Text,
            Subheading s => s.Text,
            Facts f => string.Join("; ", f.Items.Select(i => $"{i.Label}: {i.Value}")),
            Cards c => string.Join("; ", c.Items.Select(i => $"{i.Title}: {i.Big} {i.Small}")),
            _ => "",
        }));

    [Fact]
    public void The_form_sends_the_monthly_amount_and_checks_it()
    {
        var plain = new ProfileForm().Request();
        Assert.Equal((null, null), (plain.MonthlySip, plain.StepUpPct));

        var form = new ProfileForm { MonthlySip = "10,000", StepUp = "10" };
        Assert.Empty(form.Errors());
        Assert.Equal((10000d, 10d), (form.Request().MonthlySip, form.Request().StepUpPct));
        form.StepUp = "0";
        Assert.Empty(form.Errors());

        foreach (var (sip, step, expected) in new[]
        {
            ("0", "", "greater than zero"), ("2000000000", "", "too large"),
            ("", "60", "step-up"), ("", "-1", "step-up"), ("", "ten", "step-up"), ("100.5", "", "whole rupees"),
        })
        {
            var bad = new ProfileForm { MonthlySip = sip, StepUp = step };
            Assert.Contains(expected, Assert.Single(bad.Errors()), StringComparison.Ordinal);
        }
    }

    [Fact]
    public void The_monthly_plan_and_the_amount_worked_back_are_shown()
    {
        var text = Words(Screen(new()
        {
            HorizonYears = 10, Paths = 5000, StartValueInr = 100000, MonthlySipInr = 10000, StepUpPct = 10,
            InvestedInr = 2012490, TargetInr = 5000000, NeededForInr = 5000000,
            NeededMonthlyInr = 12500, NeededMonthlyLikelyInr = 17500,
        }));

        Assert.Contains("Money put in: ₹20,12,490", text, StringComparison.Ordinal);
        Assert.Contains("Simulated: ₹1,00,000 now and ₹10,000 a month, rising 10.0% a year. Target ₹50,00,000.", text, StringComparison.Ordinal);
        Assert.Contains("Monthly amount that reached ₹50,00,000", text, StringComparison.Ordinal);
        Assert.Contains("In half of the simulations: ₹12,500 a month; In 8 of 10 simulations: ₹17,500 a month", text, StringComparison.Ordinal);
        Assert.Contains("in the first year, rising 10.0% a year besides ₹1,00,000 now", text, StringComparison.Ordinal);
    }

    [Fact]
    public void A_target_alone_is_worked_back_and_a_run_without_either_is_as_before()
    {
        var alone = Words(Screen(new() { HorizonYears = 2, NeededForInr = 100, NeededMonthlyInr = 0, NeededMonthlyLikelyInr = 0 }));
        Assert.Contains("0 means the amount put in now reached the target", alone, StringComparison.Ordinal);

        var before = Words(Screen(new() { HorizonYears = 2, TargetInr = 2, StartValueInr = 1 }));
        Assert.Contains("Starting from ₹1; target ₹2.", before, StringComparison.Ordinal);
        Assert.DoesNotContain("a month", before, StringComparison.Ordinal);
        Assert.DoesNotContain("Money put in", before, StringComparison.Ordinal);
    }

    [Fact]
    public void The_monthly_split_is_listed_with_its_total_and_exported()
    {
        var session = new SessionDetail
        {
            Portfolio =
            [
                new() { Ticker = "A", Name = "Alpha", WeightPct = 60, SipInr = 6000 },
                new() { Ticker = "B", Name = "Beta", WeightPct = 40, SipInr = 4000 },
            ],
        };

        var table = Results.Build(session, null).OfType<Table>().First();

        Assert.Equal(["Holding", "Class", "Weight", "Monthly", "Goal fit"], table.Headers);
        Assert.Equal(["Total", "", "", "₹10,000", ""], table.Rows[^1]);
        Assert.Contains("Monthly", table.Help!.Keys);
        Assert.Contains("₹6,000 a month", Results.Export(session), StringComparison.Ordinal);
    }
}

namespace AIFRS.Core.Tests;

public sealed class InflationTests
{
    private static string Screen(GoalOutcome outcome) => string.Join(
        "\n",
        Results.Build(new SessionDetail { Backtest = new() { GoalOutcome = outcome } }, null).Select(b => b switch
        {
            Note n => n.Text,
            Cards c => string.Join("; ", c.Items.Select(i => $"{i.Title}: {i.Small}")),
            _ => "",
        }));

    [Fact]
    public void The_form_starts_at_the_official_target_and_shows_the_other_amount()
    {
        var form = new ProfileForm();
        Assert.Equal((4d, false), (form.Request().InflationPct, form.Request().TargetInTodaysMoney));
        Assert.Equal("", form.InflationHint);
        Assert.Contains("25 March 2026", ProfileForm.InflationSource, StringComparison.Ordinal);
        Assert.Contains("6.17% in the year to November 2026 (MoSPI, provisional)", ProfileForm.InflationSource, StringComparison.Ordinal);

        form.TargetAmount = "1000000";
        // 1.04^10 = 1.480244...
        Assert.Contains("₹10,00,000 in 10 years is worth about ₹6,75,564 in today's rupees at 4% inflation", form.InflationHint, StringComparison.Ordinal);
        Assert.Contains("becomes about ₹14,80,244", form.InflationHint, StringComparison.Ordinal);

        form.TargetInTodaysMoney = true;
        Assert.Contains("₹10,00,000 in today's rupees is about ₹14,80,244 in 10 years", form.InflationHint, StringComparison.Ordinal);
        Assert.True(form.Request().TargetInTodaysMoney);
        Assert.Empty(form.Errors());

        form.Horizon = "50";
        Assert.Contains("in 40 years", form.InflationHint, StringComparison.Ordinal);
        form.Inflation = "0";
        Assert.Contains("is about ₹10,00,000", form.InflationHint, StringComparison.Ordinal);
    }

    [Fact]
    public void A_bad_rate_or_a_missing_one_is_explained()
    {
        foreach (var rate in new[] { "-1", "21", "4.005", "four" })
        {
            var bad = new ProfileForm { Inflation = rate };
            Assert.Contains("inflation rate", Assert.Single(bad.Errors()), StringComparison.Ordinal);
        }

        var blank = new ProfileForm { Inflation = "" };
        Assert.Empty(blank.Errors());
        Assert.Null(blank.Request().InflationPct);
        blank.TargetAmount = "5";
        Assert.Equal("", blank.InflationHint);
        blank.TargetInTodaysMoney = true;
        Assert.Contains("today's rupees", Assert.Single(blank.Errors()), StringComparison.Ordinal);
        Assert.Contains("target amount", Assert.Single(new ProfileForm { TargetInTodaysMoney = true }.Errors()), StringComparison.Ordinal);
    }

    [Fact]
    public void Both_kinds_of_rupees_are_shown_and_exported()
    {
        var outcome = new GoalOutcome
        {
            HorizonYears = 10, InflationPct = 4, TargetInTodaysMoney = true, TargetInr = 1480244, TargetTodayInr = 1000000,
            P10Inr = 1100000, P50Inr = 1500000, P90Inr = 2000000,
            P10TodayInr = 743121, P50TodayInr = 1013346, P90TodayInr = 1351128,
        };

        var screen = Screen(outcome);
        Assert.Contains("Target: ₹14,80,244 in 10 years is ₹10,00,000 in today's rupees, at an assumed 4% inflation a year.", screen, StringComparison.Ordinal);
        Assert.Contains("₹15,00,000 then · ₹10,13,346 in today's rupees · median", screen, StringComparison.Ordinal);

        var text = Results.Export(new SessionDetail { FinalThesis = "Words only.", Backtest = new() { GoalOutcome = outcome } });
        Assert.Contains("₹14,80,244", text, StringComparison.Ordinal);
        Assert.Contains("₹11,00,000 / ₹15,00,000 / ₹20,00,000", text, StringComparison.Ordinal);
        Assert.Contains("₹7,43,121 / ₹10,13,346 / ₹13,51,128", text, StringComparison.Ordinal);
        Assert.EndsWith(Legal.DisclaimerWithoutAi, text.TrimEnd(), StringComparison.Ordinal);
    }

    [Fact]
    public void With_no_amounts_to_convert_nothing_is_said_about_todays_rupees()
    {
        foreach (var outcome in new[]
        {
            new GoalOutcome { HorizonYears = 5, InflationPct = 4 },
            new GoalOutcome { HorizonYears = 5, P10Inr = 1, P50Inr = 2, P90Inr = 3 },
        })
        {
            Assert.DoesNotContain("today's rupees", Screen(outcome), StringComparison.Ordinal);
            var session = new SessionDetail { Backtest = new() { GoalOutcome = outcome } };
            Assert.DoesNotContain("Inflation", Results.Export(session), StringComparison.Ordinal);
        }
    }

    [Fact]
    public void Outcomes_without_a_target_still_say_the_rate()
    {
        var outcome = new GoalOutcome
        {
            HorizonYears = 5, InflationPct = 6.5, P10Inr = 2, P50Inr = 3, P90Inr = 4,
            P10TodayInr = 1, P50TodayInr = 2, P90TodayInr = 3,
        };
        Assert.Contains("worked out at an assumed 6.5% inflation", Screen(outcome), StringComparison.Ordinal);
    }
}

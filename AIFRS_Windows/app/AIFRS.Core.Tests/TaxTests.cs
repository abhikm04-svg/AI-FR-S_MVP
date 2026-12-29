namespace AIFRS.Core.Tests;

public sealed class TaxTests
{
    private static readonly DateOnly InYear = new(2027, 3, 31);

    private static Rebalancing Rules() => new()
    {
        BeforeCagrPct = 12,
        AfterCostsCagrPct = 11.9,
        AfterTaxCagrPct = 11.5,
        RulesYear = "2026-27",
        RulesValidTo = "2027-03-31",
        Assumptions = ["Income tax slab used: 30%, the highest, because you did not choose one."],
    };

    private static SessionDetail Session(double? today = null, double? chance = 0.8) => new()
    {
        FinalThesis = "Words only.",
        Backtest = new()
        {
            Rebalancing = Rules(),
            GoalOutcome = new()
            {
                HorizonYears = 10,
                ProbabilityOfTarget = chance,
                ProbabilityOfLoss = 0.1,
                AfterTax = new()
                {
                    Poor = new(100000, 1000, 2000, 97000, today),
                    Typical = new(200000, 2000, 3000, 195000, today),
                    Good = new(300000, 3000, 4000, 293000, today),
                    ProbabilityOfTarget = chance is null ? null : 0.6,
                    ProbabilityOfLoss = 0.2,
                },
            },
        },
    };

    private static string Screen(SessionDetail session, DateOnly day) => string.Join(
        "\n",
        Results.Build(session, null, day).Select(b => b switch
        {
            Warning w => "WARNING " + w.Text,
            Bullets l => string.Join("\n", l.Items),
            Fold f => string.Join("\n", f.Items),
            Facts f => string.Join("\n", f.Items.Select(i => $"{i.Label}: {i.Value}")),
            Table t => string.Join("\n", t.Rows.Prepend(t.Headers).Select(row => string.Join(" | ", row))),
            _ => "",
        }));

    [Fact]
    public void Before_and_after_stand_side_by_side_with_tax_and_costs_apart()
    {
        var screen = Screen(Session(), InYear);
        Assert.Contains("Case | Before | Costs | Tax | After\n", screen, StringComparison.Ordinal);
        Assert.Contains("Typical | ₹2,00,000 | ₹2,000 | ₹3,000 | ₹1,95,000", screen, StringComparison.Ordinal);
        Assert.Contains("Chance of reaching, before → after: 80% → 60%", screen, StringComparison.Ordinal);
        Assert.Contains("Chance of a loss, before → after: 10% → 20%", screen, StringComparison.Ordinal);
        Assert.Contains("Before tax and costs: 12.0% a year", screen, StringComparison.Ordinal);
        Assert.Contains("After rebalancing costs and the tax on rebalancing: 11.5% a year", screen, StringComparison.Ordinal);
        Assert.Contains("because you did not choose one", screen, StringComparison.Ordinal);
        Assert.DoesNotContain("WARNING", screen, StringComparison.Ordinal);

        var real = Screen(Session(today: 150000, chance: null), InYear);
        Assert.Contains("After, today's rupees", real, StringComparison.Ordinal);
        Assert.Contains("₹1,95,000 | ₹1,50,000", real, StringComparison.Ordinal);
        Assert.DoesNotContain("Chance of reaching", real, StringComparison.Ordinal);
    }

    [Fact]
    public void Rules_from_a_past_tax_year_are_flagged_on_screen_and_in_exports()
    {
        var next = new DateOnly(2027, 4, 1);
        Assert.Contains("WARNING The tax rules used are for tax year 2026-27 and may be out of date", Screen(Session(), next), StringComparison.Ordinal);
        Assert.Contains("may be out of date", Results.Export(Session(), next), StringComparison.Ordinal);
        Assert.DoesNotContain("tax rules used", Results.Export(Session(), InYear), StringComparison.Ordinal);
    }

    [Fact]
    public void An_export_carries_the_figures_the_assumptions_and_the_disclaimer()
    {
        var text = Results.Export(Session(), InYear);
        Assert.Contains("Typical case if sold at the end: ₹2,00,000 before, costs ₹2,000, tax ₹3,000, ₹1,95,000 after", text, StringComparison.Ordinal);
        Assert.Contains("80% → 60%", text, StringComparison.Ordinal);
        Assert.Contains("After the costs of rebalancing: 11.9% a year", text, StringComparison.Ordinal);
        Assert.Contains("because you did not choose one", text, StringComparison.Ordinal);
        Assert.EndsWith(Legal.DisclaimerWithoutAi, text.TrimEnd(), StringComparison.Ordinal);

        var moneyless = Session() with { Backtest = new() { Rebalancing = Rules() } };
        var short_ = Results.Export(moneyless, InYear);
        Assert.DoesNotContain("if sold at the end", short_, StringComparison.Ordinal);
        Assert.Contains("After rebalancing costs and the tax on rebalancing", short_, StringComparison.Ordinal);
    }

    [Fact]
    public void Monthly_amounts_say_they_are_before_tax_beside_the_after_tax_figures()
    {
        var session = Session();
        var outcome = session.Backtest!.GoalOutcome! with { NeededForInr = 100, NeededMonthlyInr = 1, NeededMonthlyLikelyInr = 2 };
        var taxed = session with { Backtest = session.Backtest with { GoalOutcome = outcome } };
        var plain = session with { Backtest = new() { GoalOutcome = outcome with { AfterTax = null } } };
        const string Said = "The amounts are before tax and costs.";

        Assert.Contains(Said, Notes(taxed), StringComparison.Ordinal);
        Assert.Contains(Said, Results.Export(taxed, InYear), StringComparison.Ordinal);
        Assert.DoesNotContain(Said, Notes(plain), StringComparison.Ordinal);
        Assert.DoesNotContain(Said, Results.Export(plain, InYear), StringComparison.Ordinal);

        static string Notes(SessionDetail of) =>
            string.Join("\n", Results.Build(of, null, InYear).OfType<Note>().Select(n => n.Text));
    }

    [Fact]
    public void The_form_asks_for_the_view_and_assumes_the_highest_slab_until_told()
    {
        var form = new ProfileForm();
        Assert.Equal(new TaxChoice(30, false, 0, 1, 0.1), form.Request().Tax);

        form.Slab = "5";
        form.Surcharge = "10";
        form.ExitLoad = "0";
        form.TradingCost = "0.25";
        Assert.Equal(new TaxChoice(5, true, 10, 0, 0.25), form.Request().Tax);

        foreach (var (load, trade, said) in new[] { ("6", "0.1", "exit load"), ("", "0.1", "exit load"), ("1", "3", "trading costs") })
        {
            var bad = new ProfileForm { ExitLoad = load, TradingCost = trade };
            Assert.Contains(said, Assert.Single(bad.Errors()), StringComparison.Ordinal);
            bad.ShowAfterTax = false;
            Assert.Empty(bad.Errors());
            Assert.Null(bad.Request().Tax);
        }
    }
}

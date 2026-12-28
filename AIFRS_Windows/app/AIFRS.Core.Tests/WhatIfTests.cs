using System.Text.Json;

namespace AIFRS.Core.Tests;

public sealed class WhatIfTests(Engine engine) : IClassFixture<Engine>
{
    private static readonly string[] Levels =
        ["Ultra Conservative", "Conservative", "Moderate", "Aggressive", "Very Aggressive", "Speculative / High Alpha"];

    private static WhatIfStart Start(
        WhatIfValues values, string risk = "\"Moderate\"", TaxChoice? tax = null) => new()
    {
        Values = values,
        RiskLevels = [.. Levels],
        UserPrefs = new()
        {
            Instruments = ["Stocks"], Risk = JsonDocument.Parse(risk).RootElement, TargetReturn = "14",
            GoalType = "retirement", TargetAmount = 2500000, InflationPct = 4, TargetInTodaysMoney = true, Tax = tax,
        },
    };

    [Fact]
    public void Untouched_sliders_hold_exactly_what_the_analysis_used()
    {
        var values = new WhatIfValues(123457, 3333, 7.25, 7, "Moderate");
        var model = new WhatIfModel(Start(values));
        Assert.Equal(values, model.Values);
        var none = new WhatIfValues(null, null, null, 0.5, "Moderate");
        Assert.Equal(none, new WhatIfModel(Start(none)).Values);
        Assert.Equal("Starting amount: ₹1,23,457", model.Capital.Header);
        Assert.Equal("Risk level: Moderate", model.Risk.Header);
        Assert.Equal("Years: 7 years", model.Years.Header);
        Assert.Equal("Yearly step-up: 7.25%", model.StepUp.Header);
        model.StepUp.Position = 1;
        Assert.Equal("Yearly step-up: 8.25%", model.StepUp.Header);
    }

    [Fact]
    public void Each_slider_moves_in_useful_steps_and_stops_at_its_limits()
    {
        var model = new WhatIfModel(Start(new(500000, 10000, 5, 10, "Moderate")));
        foreach (var slider in model.Sliders)
        {
            slider.Position = 1;
        }

        Assert.Equal(new WhatIfValues(520000, 11000, 6, 10.5, "Aggressive"), model.Values);

        foreach (var slider in model.Sliders)
        {
            slider.Position = slider.Lowest;
        }

        Assert.Equal(new WhatIfValues(0, 0, 0, 0.5, "Ultra Conservative"), model.Values);

        foreach (var slider in model.Sliders)
        {
            slider.Position = slider.Highest;
        }

        Assert.Equal(new WhatIfValues(2000000, 100000, 50, 40, "Speculative / High Alpha"), model.Values);

        var empty = new WhatIfModel(Start(new(null, null, null, 45, "Moderate")));
        (empty.Capital.Position, empty.Sip.Position, empty.Years.Position) = (1, 1, empty.Years.Highest);
        Assert.Equal((50000d, 1000d, 45d), (empty.Values.Capital!.Value, empty.Values.MonthlySip!.Value, empty.Values.HorizonYears));
    }

    [Fact]
    public void A_risk_level_that_changes_nothing_says_why()
    {
        var model = new WhatIfModel(Start(new(1, null, null, 5, "Moderate")));
        var own = new WhatIfAnswer { Mix = new Dictionary<string, double> { ["equity"] = 75, ["debt"] = 25 } };
        Assert.Null(model.SameMix(own));
        model.Risk.Position = 1;
        Assert.StartsWith("Aggressive gives the same mix as Moderate here", model.SameMix(own), StringComparison.Ordinal);
        Assert.Null(model.SameMix(own with { Mix = new Dictionary<string, double> { ["equity"] = 60, ["debt"] = 40 } }));
        Assert.Null(model.SameMix(own with { Mix = new Dictionary<string, double> { ["equity"] = 75 } }));
    }

    [Fact]
    public void Only_the_latest_question_counts()
    {
        var model = new WhatIfModel(Start(new(1, null, null, 5, "Moderate")));
        var first = model.Ask();
        var second = model.Ask();
        Assert.False(model.IsLatest(first));
        Assert.True(model.IsLatest(second));
    }

    [Fact]
    public void The_form_for_a_full_analysis_takes_the_sliders_values()
    {
        var model = new WhatIfModel(Start(new(500000, null, null, 10, "Moderate"), "[\"Conservative\",\"Moderate\"]", new(20, true, 10, 2, 0.5)));
        var kept = model.Form();
        Assert.True(kept.RiskIsRange);
        Assert.Equal(("Conservative", "Moderate"), (kept.RiskFrom, kept.RiskTo));
        Assert.Equal(("500000", "", "10", "2500000"), (kept.Capital, kept.MonthlySip, kept.Horizon, kept.TargetAmount));
        Assert.Equal(("14", "retirement", "4", true), (kept.TargetReturn, kept.GoalType, kept.Inflation, kept.TargetInTodaysMoney));
        Assert.Equal(("20", "10", "2", "0.5"), (kept.Slab, kept.Surcharge, kept.ExitLoad, kept.TradingCost));
        Assert.Empty(kept.Errors());
        Assert.Equal(["Stocks"], kept.Instruments);
        // The analysis's own 4% is not replaced by today's suggestion.
        Assert.False(kept.Suggest(new([], 4, "31 March 2031", 10, 4.43, 6.5)));
        Assert.Equal("4", kept.Inflation);

        model.Risk.Position = -1;
        model.Capital.Position = model.Capital.Lowest;
        model.Sip.Position = 2;
        var moved = model.Form();
        Assert.False(moved.RiskIsRange);
        Assert.Equal(("Conservative", "", "2000"), (moved.Risk, moved.Capital, moved.MonthlySip));

        var plain = new WhatIfModel(Start(new(null, null, null, 3, "Moderate"))).Form();
        Assert.False(plain.ShowAfterTax);
        Assert.Equal(("Moderate", ProfileForm.NoSlab), (plain.Risk, plain.Slab));
        var unchosen = new WhatIfModel(Start(new(1, null, null, 3, "Moderate"), tax: new(30, false, 0, 1, 0.1))).Form();
        Assert.Equal((true, ProfileForm.NoSlab), (unchosen.ShowAfterTax, unchosen.Slab));
    }

    [Fact]
    public void Values_nobody_moved_reach_the_form_in_full()
    {
        var form = new WhatIfModel(Start(new(100000.125, null, 7.25, 7.125, "Moderate"), tax: new(30, true, 0, 0.004, 0.025))).Form();
        Assert.Equal(("100000.125", "7.25", "7.125", "0.004", "0.025"), (form.Capital, form.StepUp, form.Horizon, form.ExitLoad, form.TradingCost));
        Assert.Equal((0.004, 0.025), (form.Request().Tax!.ExitLoadPct, form.Request().Tax!.TradingCostPct));
    }

    [Fact]
    public async Task The_engine_answers_with_the_reports_numbers_until_a_slider_moves()
    {
        await engine.Api.ChangeSettings("");
        var form = new ProfileForm { Capital = "500000", TargetAmount = "900000" };
        var id = await engine.Api.CreateSession(form.Request());
        await engine.Api.Run(id);
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(120));
        await foreach (var _ in engine.Api.Watch(id, limit.Token))
        {
        }

        var report = (await engine.Api.Session(id)).Backtest!.GoalOutcome!;
        var model = new WhatIfModel(await engine.Api.WhatIfStart(id));
        var same = await engine.Api.WhatIf(id, model.Values);
        Assert.Equal(JsonSerializer.Serialize(report), JsonSerializer.Serialize(same.GoalOutcome));
        Assert.Equal(Results.WhatIfSummary(new() { GoalOutcome = report }), Results.WhatIfSummary(same));
        Assert.InRange(same.Mix.Values.Sum(), 99.99, 100.01);
        // The installed-app test moves the risk slider on the form's default goal.
        Assert.Null(model.RiskUnavailable);

        model.Capital.Position = 5;
        var more = await engine.Api.WhatIf(id, model.Values);
        Assert.True(more.GoalOutcome!.P50Inr > report.P50Inr);
        Assert.Empty(model.Form().Errors());

        var shown = Results.WhatIf(more);
        Assert.Contains(shown, b => b is Cards);
        Assert.Contains(shown, b => b is Facts f && f.Items.Any(i => i.Label == "Typical case after tax and costs"));
        Assert.Contains(shown, b => b is Facts f && f.Items.Any(i => i.Label == "Equity"));
    }

    [Fact]
    public void Every_chance_says_its_basis()
    {
        var outcome = new GoalOutcome
        {
            ProbabilityOfTarget = 0.84,
            P50Inr = 200000,
            AfterTax = new() { ProbabilityOfTarget = 0, Typical = new(200000, 0, 50000, 150000) },
        };
        var line = Results.WhatIfSummary(new() { GoalOutcome = outcome });
        Assert.Equal(
            "Chance of reaching the target: 0% after tax and costs, 84% before them. Typical case: ₹1,50,000 after tax and costs.",
            line);
        Assert.Equal(
            "Chance of reaching the target: 84% before tax and costs",
            Results.ChanceLine(new() { ProbabilityOfTarget = 0.84 }));

    }

    [Fact]
    public void The_cards_lead_with_the_same_basis_as_the_report()
    {
        var outcome = new GoalOutcome
        {
            HorizonYears = 10,
            ProbabilityOfTarget = 0.84,
            ProbabilityOfLoss = 0.1,
            InvestedInr = 100000,
            P10Multiple = 1.1,
            P50Multiple = 2,
            P90Multiple = 3,
            P10Inr = 110000,
            P50Inr = 200000,
            P90Inr = 300000,
            AfterTax = new()
            {
                ProbabilityOfTarget = 0.6,
                ProbabilityOfLoss = 0.2,
                Poor = new(110000, 0, 5000, 105000),
                Typical = new(200000, 0, 50000, 150000),
                Good = new(300000, 0, 80000, 220000),
            },
        };
        var cards = Results.WhatIf(new() { GoalOutcome = outcome }).OfType<Cards>().Single().Items;
        var report = Results.Build(
            new SessionDetail { Status = "completed", Backtest = new() { GoalOutcome = outcome } }, null)
            .OfType<Cards>().First().Items;

        Assert.Equal(
            report.Single(c => c.Title == "Chance of reaching the goal").Big,
            cards.Single(c => c.Title == "Chance of reaching").Big);
        Assert.Equal(
            report.Single(c => c.Title == "Typical outcome").Big,
            cards.Single(c => c.Title == "Typical case").Big);
        Assert.Equal(
            ["60%", "20%", "₹1,05,000", "₹1,50,000", "₹2,20,000"],
            cards.Where(c => c.Title != "Money put in").Select(c => c.Big));
        Assert.All(
            cards.Where(c => c.Title != "Money put in"),
            c =>
            {
                Assert.Contains("after tax and costs", c.Small, StringComparison.Ordinal);
                Assert.EndsWith("before them", c.Small, StringComparison.Ordinal);
            });
        Assert.Contains("₹2,00,000, 2.00×, before them", cards.Single(c => c.Title == "Typical case").Small, StringComparison.Ordinal);

        // With no tax worked out, every figure says it is before it.
        var plain = Results.WhatIf(new() { GoalOutcome = outcome with { AfterTax = null } }).OfType<Cards>().Single().Items;
        Assert.All(
            plain.Where(c => c.Title != "Money put in"),
            c => Assert.EndsWith("before tax and costs", c.Small, StringComparison.Ordinal));
    }

    [Fact]
    public void An_answer_reads_as_one_line()
    {
        var answer = new WhatIfAnswer { GoalOutcome = new() { P50Multiple = 1.5 }, Notes = ["Same holdings."] };
        Assert.Equal("Typical case: 1.50× before tax and costs.", Results.WhatIfSummary(answer));
        Assert.Equal("No simulation is possible for these values.", Results.WhatIfSummary(new()));
        Assert.Contains(Results.WhatIf(answer), b => b is Note { Text: "Same holdings." });
        Assert.DoesNotContain(Results.WhatIf(new()), b => b is Cards);
    }
}

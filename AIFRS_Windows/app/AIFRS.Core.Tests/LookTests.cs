namespace AIFRS.Core.Tests;

public sealed class LookTests
{
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void Every_colour_can_be_read_on_what_it_is_drawn_on(bool dark)
    {
        var colours = dark ? Look.Dark : Look.Light;
        foreach (var behind in new[] { colours.Page, colours.Card })
        {
            // Text needs 4.5 to 1; the marks of a chart, 3 to 1.
            Assert.All(new[] { colours.Muted, colours.Gain, colours.Loss }, c => Assert.True(Look.Contrast(c, behind) >= 4.5, $"{c:X6} on {behind:X6}"));
            Assert.All(colours.Series, c => Assert.True(Look.Contrast(c, behind) >= 3, $"{c:X6} on {behind:X6}"));
        }

        Assert.Equal(8, colours.Series.Distinct().Count());
        // Equity, debt and gold each keep a colour that no chart line borrows.
        int[] classes = [colours.Equity, colours.Debt, colours.Gold];
        Assert.Equal(3, classes.Distinct().Count());
        Assert.Empty(classes.Intersect(colours.Series));
        foreach (var behind in new[] { colours.Page, colours.Card })
        {
            Assert.All(classes, c => Assert.True(Look.Contrast(c, behind) >= 3, $"{c:X6} on {behind:X6}"));
        }
    }

    [Fact]
    public void Contrast_is_measured_as_the_standard_does()
    {
        Assert.Equal(21, Look.Contrast(0, 0xFFFFFF), 6);
        Assert.Equal(1, Look.Contrast(0x808080, 0x808080), 6);
    }

    [Theory]
    [InlineData("+12.5%", Tone.Gain)]
    [InlineData("-3.0%", Tone.Loss)]
    [InlineData("-₹500", Tone.Loss)]
    [InlineData("₹-1,25,000", Tone.Loss)]
    [InlineData("12.5%", Tone.Plain)]
    [InlineData("+0.0%", Tone.Plain)]
    [InlineData("-", Tone.Plain)]
    [InlineData("-5 years of history", Tone.Plain)]
    public void Only_a_signed_figure_is_a_gain_or_a_loss(string text, Tone tone) => Assert.Equal(tone, Look.ToneOf(text));

    [Fact]
    public void A_column_of_figures_is_known_from_its_cells()
    {
        IReadOnlyList<IReadOnlyList<string>> rows =
            [["Infy", "10.0%", "₹1,00,000", "N/A", ""], ["M&M", "-", "₹5", Format.Missing, "x"]];
        Assert.Equal([false, true, true, false, false], Enumerable.Range(0, 5).Select(c => Look.Figures(rows, c)));
    }

    /// <summary>Every message the engine sends for a stopped run (engine.rs, backtester.rs, scoring.rs
    /// and the data sources).</summary>
    [Theory]
    [InlineData("The analysis failed unexpectedly. Please try again.", "This is a fault in the app")]
    [InlineData("The analysis took too long and was stopped. Please try again.", "Start it again. Choosing fewer investment types")]
    [InlineData("NSE equity list failed: could not connect", "Check your internet")]
    [InlineData("Yahoo Finance sign-on timed out", "Check your internet")]
    [InlineData("No candidate assets were found for the selected instruments.", "Check your internet")]
    [InlineData("No price history could be loaded for the selected instruments.", "Check your internet")]
    [InlineData("No assets met the limits for a 5-year wealth goal (volatility up to 20%, drawdown no worse than -30%, at least 3 year(s) of history). Try adding Mutual Funds/ETFs to the instruments, loosening the risk band, or lengthening the horizon.", "Change your goal")]
    [InlineData("None of the shortlisted assets have enough price history to build a portfolio from.", "Change your goal")]
    [InlineData("The illustrative portfolio's holdings do not share enough overlapping price history to backtest.", "Change your goal")]
    public void A_stopped_run_is_told_what_to_do(string message, string advice) =>
        Assert.StartsWith(advice, Failures.NextStep(message), StringComparison.Ordinal);

    [Fact]
    public void The_numbers_of_dots_that_crowd_each_other_stay_apart()
    {
        var dots = Enumerable.Range(0, 6).Select(i => new Dot(500 + (i % 2), 100 + (i * 3), 6, "", true)).ToList();
        var places = Charts.Numbers(dots, 520, 300);
        Assert.Equal(6, places.Count);
        for (var i = 0; i < places.Count; i++)
        {
            Assert.InRange(places[i].X, 0, 504);
            Assert.InRange(places[i].Y, 0, 284);
            for (var j = i + 1; j < places.Count; j++)
            {
                Assert.True(Math.Abs(places[i].X - places[j].X) >= 16 || Math.Abs(places[i].Y - places[j].Y) >= 16, $"{i} and {j}");
            }
        }

        // With no room at all, the number sits beside its dot.
        Assert.Single(Charts.Numbers([new Dot(1, 1, 6, "", false)], 2, 2));
    }

    [Fact]
    public void Only_a_few_sections_are_linked_and_only_some_stops_are_retried()
    {
        Assert.Equal("Portfolio", Look.Jump("Suggested portfolio"));
        Assert.Null(Look.Jump("Stocks · Equity"));
        Assert.True(Failures.Retryable("NSE equity list failed: could not connect"));
        Assert.False(Failures.Retryable("No assets met the limits for a 5-year wealth goal."));
    }

    [Fact]
    public void A_target_below_the_money_put_in_is_not_given_a_chance()
    {
        var outcome = new GoalOutcome { ProbabilityOfTarget = 1, TargetInr = 500000, StartValueInr = 1000000, HorizonYears = 10 };
        var session = new SessionDetail { Status = "completed", Backtest = new() { GoalOutcome = outcome } };
        var cards = Results.Build(session, null).OfType<Cards>().SelectMany(c => c.Items).ToList();
        Assert.Equal(
            ["needs no growth", "needs no growth"],
            cards.Where(c => c.Title.StartsWith("Chance of reaching", StringComparison.Ordinal)).Select(c => c.Big));
        Assert.DoesNotContain("100%", Results.Export(session), StringComparison.Ordinal);
        Assert.Contains("needs no growth", Results.WhatIfSummary(new() { GoalOutcome = outcome }), StringComparison.Ordinal);
        // Money paid in monthly counts as put in too.
        Assert.False((outcome with { InvestedInr = 100000 }).NeedsNoGrowth);
    }

    [Fact]
    public void A_fund_that_barely_moves_is_given_no_ratio_and_every_figure_says_its_period()
    {
        var liquid = new AssetMetrics { Name = "Liquid", VolatilityPct = 0, VolHistPct = 0.2, SharpeRatio = 3487.2, SharpeHist = 900, SortinoRatio = 5000, GoalScore = 90, InstrumentType = "Stocks", AssetClass = "equity" };
        Assert.Equal(("n/a", "n/a", "n/a"), (liquid.Sharpe1Y, liquid.Sharpe, liquid.Sortino));
        var share = new AssetMetrics { Name = "Share", VolatilityPct = 20, VolHistPct = 22, SharpeRatio = 1.36, SharpeHist = 0.21, GoalScore = 50, InstrumentType = "Stocks", AssetClass = "equity", CagrPct = 9 };
        var blocks = Results.Build(new SessionDetail { Status = "completed", AnalyzedMetrics = [liquid, share] }, null);
        var table = blocks.OfType<Table>().Single(t => t.Headers.Contains("Sharpe (history)"));
        var row = table.Rows.Single(r => r[0] == "Share");
        // The list and the table give the same ratio.
        Assert.Equal("0.21", row[table.Headers.ToList().IndexOf("Sharpe (history)")]);
        Assert.Contains(blocks.OfType<Note>(), n => n.Text == AssetMetrics.FloorNote);
        var lists = string.Join("\n", blocks.OfType<Bullets>().SelectMany(b => b.Items));
        Assert.Contains("Sharpe 0.21 (history)", lists, StringComparison.Ordinal);
    }

    [Fact]
    public void The_rebalancing_line_cannot_be_read_as_the_return_after_tax()
    {
        var rebalancing = new Rebalancing { BeforeCagrPct = 20.83, AfterCostsCagrPct = 20.83, AfterTaxCagrPct = 20.83, RulesValidTo = "2027-03-31" };
        var session = new SessionDetail { Status = "completed", Backtest = new() { Rebalancing = rebalancing } };
        var text = Results.Export(session);
        Assert.Contains("After rebalancing costs and the tax on rebalancing: 20.8%", text, StringComparison.Ordinal);
        Assert.Contains("less than 0.01 points", text, StringComparison.Ordinal);
        Assert.Contains("This is not the return after tax", text, StringComparison.Ordinal);
        Assert.Contains(Results.Build(session, null).OfType<Note>(), n => n.Text.Contains("This is not the return after tax", StringComparison.Ordinal));
    }

    [Fact]
    public void A_target_put_in_but_not_certain_keeps_its_chance_everywhere()
    {
        var outcome = new GoalOutcome { TargetInr = 1000000, StartValueInr = 1000000, ProbabilityOfTarget = 0.75 };
        Assert.Equal("75%, needs no growth", outcome.Chance(0.75));
        Assert.Equal("needs no growth", outcome.Chance(1));
        var session = new SessionDetail
        {
            Status = "completed",
            Backtest = new() { GoalOutcome = outcome },
            Rates = new([]),
            Scenarios = new([new("rates", 1, 1, null, null)], []),
        };
        var table = Results.Build(session, null).OfType<Table>().Single(t => t.Headers.Contains("Chance of the target"));
        Assert.Equal("needs no growth", table.Rows[0][1]);
        Assert.Contains("chance of the target needs no growth", Results.Export(session), StringComparison.Ordinal);
        var plan = new Plan { NeedsNoGrowth = true, StartChance = 1, Standing = new("on_track", 0.75, 2, "2026-01-01") };
        // From a value that has since fallen, the target may well need growth.
        Assert.DoesNotContain("needs no growth", Plans.Summary(plan), StringComparison.Ordinal);
        Assert.Contains("75%", Plans.Summary(plan), StringComparison.Ordinal);
        var card = Results.Build(
            new SessionDetail { Status = "completed", Backtest = new() { GoalOutcome = outcome with { AfterTax = new() { ProbabilityOfTarget = 0.75 } } } }, null)
            .OfType<Cards>().First().Items.Single(c => c.Title == "Chance of reaching the goal");
        Assert.Equal("75%, needs no growth", card.Big);
        Assert.Equal("in the simulations, after tax and costs", card.Small);
        Assert.Contains(Plans.Build(plan).OfType<Facts>().First().Items, i => i.Value == "needs no growth");
    }

    [Fact]
    public void A_portfolio_that_barely_moves_is_given_no_ratio()
    {
        var still = new PortfolioStats { VolatilityPct = 0.2, SharpeRatio = 30, SortinoRatio = 40 };
        var blocks = Results.Build(new SessionDetail { Status = "completed", Backtest = new() { Portfolio = still } }, null);
        var table = blocks.OfType<Table>().First(t => t.Rows.Any(r => r[0] == "Sharpe ratio"));
        Assert.All(table.Rows.Where(r => r[0] is "Sharpe ratio" or "Sortino ratio"), r => Assert.Equal("n/a", r[1]));
        Assert.Contains(blocks.OfType<Note>(), n => n.Text == AssetMetrics.FloorNote);
    }

    [Fact]
    public void A_report_written_without_AI_does_not_say_AI_wrote_it()
    {
        Assert.Contains("AI-generated", Legal.For("Gemini"), StringComparison.Ordinal);
        var session = new SessionDetail { Status = "completed" };
        Assert.EndsWith(Legal.DisclaimerWithoutAi, Results.Export(session).TrimEnd(), StringComparison.Ordinal);
        Assert.DoesNotContain("AI-generated", Results.Export(session), StringComparison.Ordinal);
    }

    [Fact]
    public void A_small_chance_is_not_shown_as_none_and_none_comes_with_what_to_try()
    {
        Assert.Equal(("less than 1%", "0%"), (Format.FractionPct(0.004), Format.FractionPct(0)));
        (string Title, string Big, string Small) Never(string target) => Results.Build(
            new SessionDetail { Backtest = new() { GoalOutcome = new() { ProbabilityOfTarget = 0, TargetDescription = target } } }, null)
            .OfType<Cards>().First().Items[0];
        var card = Never("Reach ₹50,00,000 from ₹10,00,000");
        Assert.Equal("0%", card.Big);
        Assert.Contains("What if", card.Small, StringComparison.Ordinal);
        var rate = Never("Earn 12% a year for 10 years").Small;
        Assert.Contains("target return is above", rate, StringComparison.Ordinal);
        Assert.DoesNotContain("What if", rate, StringComparison.Ordinal);
    }

    [Fact]
    public void The_last_choices_start_the_next_analysis()
    {
        var form = new ProfileForm { Risk = "Aggressive", Horizon = "7", Capital = "5,00,000", GoalType = "retirement", ShowAfterTax = false };
        form.Toggle("Gold/Commodities", false);
        form.KeepInflation("5");
        var next = ProfileForm.From(form.Kept());
        Assert.Equal(("Aggressive", "7", "5,00,000", "retirement", "5", false), (next.Risk, next.Horizon, next.Capital, next.GoalType, next.Inflation, next.ShowAfterTax));
        Assert.DoesNotContain("Gold/Commodities", next.Instruments);
        Assert.Equal("inflation 5% a year, results before tax and costs only", next.AssumptionsLine);
        Assert.Equal("inflation 4% a year, results after tax and costs too", ProfileForm.From(new ProfileForm().Kept()).AssumptionsLine);
        Assert.Equal("no inflation figure, results after tax and costs too", new ProfileForm { Inflation = "" }.AssumptionsLine);
        foreach (var spoilt in new[] { null, "not json", "{}", "null", form.Kept().Replace("Aggressive", "Reckless", StringComparison.Ordinal) })
        {
            Assert.Equal("Moderate", ProfileForm.From(spoilt).Risk);
        }
    }

    [Fact]
    public void A_run_says_which_step_it_is_on_and_how_long_it_has_taken()
    {
        var states = Agents.States(new Progress("running", "analyzing", null, null));
        Assert.Equal("Step 2 of 4 · 1:05 so far", Agents.Where(states, TimeSpan.FromSeconds(65)));
        Assert.Equal("Step 1 of 4 · 0:00 so far", Agents.Where(Agents.States(null), TimeSpan.FromSeconds(-3)));
        Assert.Equal("Step 4 of 4 · 61:00 so far", Agents.Where([StepState.Done, StepState.Done, StepState.Done, StepState.Done], TimeSpan.FromMinutes(61)));
        Assert.Equal("Start it again whenever you like.", Failures.NextStep("You stopped this analysis."));
        Assert.True(Failures.Retryable("You stopped this analysis."));
    }

    [Fact]
    public void The_report_on_screen_leaves_the_assumptions_to_their_fold_and_a_copy_keeps_them()
    {
        var session = new SessionDetail
        {
            FinalThesis = "# **Risk Factors**\n- One.\n\n# **Tax Assumptions and Sources**\n- Rules for a year.\n\n---\n\n# **Disclaimer**\n" + Legal.DisclaimerWithoutAi,
            Backtest = new() { Rebalancing = new() { Assumptions = ["Rules for a year."] } },
        };
        var shown = Results.Build(session, null);
        var report = string.Join("\n", shown.OfType<Report>().Single().Lines.Select(l => l.Text));
        Assert.DoesNotContain("Rules for a year.", report, StringComparison.Ordinal);
        Assert.Contains("One.", report, StringComparison.Ordinal);
        Assert.Contains(Legal.DisclaimerWithoutAi.Split('.')[0], report, StringComparison.Ordinal);
        Assert.Equal(["Rules for a year."], shown.OfType<Fold>().Single().Items);
        Assert.Contains("Rules for a year.", Results.Export(session), StringComparison.Ordinal);
    }

    [Fact]
    public void History_says_what_each_analysis_was_asked_for()
    {
        var done = new SessionSummary("a", "Retirement", "completed", DateTimeOffset.UnixEpoch)
        {
            HorizonYears = 25,
            Risk = "Moderate",
            TargetInr = 5000000,
            Mix = new() { ["gold"] = 10, ["equity"] = 75, ["debt"] = 15 },
        };
        Assert.Equal($"{Format.Years(25)} · Moderate risk · target ₹50,00,000 · equity 75%, debt 15%, gold 10%", History.Asked(done));
        Assert.Equal("no target", History.Asked(new SessionSummary("b", "Wealth", "pending", DateTimeOffset.UnixEpoch)));
        var held = done with { Mix = new() { ["cash"] = 15, ["gold"] = 10, ["equity"] = 75 } };
        Assert.EndsWith("equity 75%, gold 10%, not invested 15%", History.Asked(held), StringComparison.Ordinal);
        Assert.Equal(["Completed", "Running", "Stopped", "Not started"], new[] { "completed", "running", "failed", "pending" }.Select(History.Status));
        Assert.True(History.Matches(done, " retire ") && History.Matches(done, "gold") && History.Matches(done, ""));
        Assert.False(History.Matches(done, "stopped"));
    }

    [Fact]
    public void Dates_read_the_same_whatever_the_region()
    {
        Assert.Equal("28 Dec 2026", Format.Day("2026-12-28"));
        Assert.Equal("soon", Format.Day("soon"));
        Assert.Equal("5 Jan 2026, 09:07", Format.Moment(new DateTime(2026, 1, 5, 9, 7, 0)));
    }

    [Fact]
    public void No_screen_writes_a_date_as_year_month_day()
    {
        var (start, end) = ("2021-01-04", "2026-12-28");
        var session = new SessionDetail
        {
            Backtest = new() { Start = start, End = end, OutOfSample = new() { Periods = 2, Start = start, End = end } },
        };
        var held = new HoldingsReport
        {
            AsOf = end,
            Holdings = [new HoldingReport { Name = "A fund", AssetClass = "equity", ValueFromStatement = true, Value = 5, ValueDate = end }],
            Backtest = new HeldBacktest { Start = start, End = end, BenchmarkLabel = "Nifty" },
        };
        var plan = new Plan
        {
            GoalDate = end,
            Start = start,
            Range = [new PlanPoint(end, 1, 2, 3)],
            Entries = [new PlanEntry(1, start, 5, 4)],
        };
        var words = Results.Build(session, null).Concat(Portfolios.Build(held)).Concat(Plans.Build(plan)).SelectMany(block => block switch
        {
            Table t => t.Rows.SelectMany(row => row),
            Section s => [s.Subtitle ?? ""],
            Note n => [n.Text],
            Facts f => f.Items.Select(i => i.Value),
            Bullets b => b.Items,
            _ => Array.Empty<string>(),
        }).ToList();
        Assert.Contains(words, w => w.Contains("28 Dec 2026", StringComparison.Ordinal));
        Assert.All(words, w => Assert.DoesNotMatch(@"\d{4}-\d{2}-\d{2}", w));
    }

    [Fact]
    public void A_chart_of_rupees_says_rupees_and_starts_no_lower_than_nothing()
    {
        IReadOnlyList<(string, IReadOnlyList<PricePoint>)> series =
            [("Typical", [new PricePoint("2027-01-28", 30000), new PricePoint("2051-12-28", 51896564)])];
        var layout = Charts.Lines(series, 500, 300, rupees: true);
        Assert.Equal("₹0", layout.Y[0].Label);
        Assert.All(layout.Y, tick => Assert.StartsWith("₹", tick.Label, StringComparison.Ordinal));
        Assert.Equal("28 Dec 2051\nTypical: ₹5,18,96,564", Charts.Read(series, 1, 500, 300, rupees: true).Text);
        // A chart of something else is written as it was.
        Assert.DoesNotContain("₹", Charts.Lines(series, 500, 300).Y[0].Label, StringComparison.Ordinal);
    }

    [Fact]
    public void A_plan_says_the_basis_of_each_chance()
    {
        static List<(string Label, string Value)> Facts(Plan plan) => [.. Plans.Build(plan).OfType<Facts>().Single().Items];
        var both = Facts(new Plan { Start = "2026-12-28", GoalDate = "2051-12-28", StartChance = 0.03, StartChanceAfterTax = 0 });
        Assert.Contains(both, f => f.Label.EndsWith("before tax and costs", StringComparison.Ordinal) && f.Value == "3%");
        Assert.Contains(both, f => f.Label.Contains("after tax and costs", StringComparison.Ordinal));
        // Nothing on the page then says that every figure is before tax.
        var notes = Plans.Build(new Plan { Start = "2026-12-28", GoalDate = "2051-12-28", StartChanceAfterTax = 0, Rule = "Check-ins are before tax and costs." });
        Assert.DoesNotContain(notes.OfType<Note>(), n => n.Text.Contains("outcomes are not forecasts, and", StringComparison.Ordinal));
        var one = Facts(new Plan { Start = "2026-12-28", GoalDate = "2051-12-28", StartChance = 0.03 });
        Assert.DoesNotContain(one, f => f.Label.Contains("after tax", StringComparison.Ordinal));
    }

    [Fact]
    public void A_typed_amount_is_written_out_with_its_commas()
    {
        Assert.Equal("₹5,00,00,000", ProfileForm.Echo("50000000"));
        Assert.Equal("₹5,00,00,000", ProfileForm.Echo(" 5,00,00,000 "));
        Assert.Equal("", ProfileForm.Echo(""));
        Assert.Equal("", ProfileForm.Echo("-5"));
        Assert.Equal("", ProfileForm.Echo("lots"));
    }

    [Fact]
    public void A_past_run_says_the_return_it_asked_for()
    {
        string Line(string? rate, double? amount = null) => History.Asked(new SessionSummary("a", "Wealth", "completed", default) { TargetReturn = rate, TargetInr = amount });
        Assert.Contains("12% a year", Line("12"), StringComparison.Ordinal);
        Assert.Contains("over 30% a year", Line("30+"), StringComparison.Ordinal);
        Assert.Contains("target ₹5,00,000", Line("12", 500000), StringComparison.Ordinal);
        Assert.Contains("no target", Line(null), StringComparison.Ordinal);
    }

    [Fact]
    public void The_typical_yearly_return_counts_when_the_money_went_in()
    {
        var lump = new GoalOutcome { HorizonYears = 10, P50Multiple = Math.Pow(1.08, 10) };
        Assert.Equal(8, lump.TypicalYearlyPct()!.Value, 6);

        // Twelve payments of 1,000 and 10,000 at the start, all growing at 10% a year.
        var ended = (10000 * 1.1) + Enumerable.Range(0, 12).Sum(m => 1000 * Math.Pow(1.1, (12 - m) / 12.0));
        var monthly = new GoalOutcome { HorizonYears = 1, MonthlySipInr = 1000, InvestedInr = 22000, P50Multiple = ended / 22000 };
        Assert.Equal(10, monthly.TypicalYearlyPct()!.Value, 6);
        Assert.Null(new GoalOutcome { HorizonYears = 5 }.TypicalYearlyPct());
    }

    [Fact]
    public void A_gap_points_to_its_reason_only_where_one_is_given()
    {
        string Gold(params string[] warnings) => Results.Build(
            new SessionDetail
            {
                Portfolio = [new() { AssetClass = "equity", WeightPct = 95 }],
                GoalAssessment = new() { IdealMix = new() { ["equity"] = 95, ["gold"] = 5 }, Warnings = [.. warnings] },
            },
            null).OfType<Note>().Select(n => n.Text).Single(t => t.StartsWith("No gold", StringComparison.Ordinal));
        Assert.DoesNotContain("says why", Gold(), StringComparison.Ordinal);
        Assert.Contains("says why", Gold("Gold/Commodities was not ticked."), StringComparison.Ordinal);
    }

    [Fact]
    public void An_all_gold_portfolio_is_warned_about_once_beside_it_and_in_a_copy()
    {
        const string warning = "Everything in this portfolio is in one asset: gold. Debt mutual funds would be safer.";
        var session = new SessionDetail
        {
            Status = "completed",
            FinalThesis = Legal.WithDisclaimer("Commentary."),
            GoalAssessment = new() { IdealMix = new() { ["debt"] = 50, ["gold"] = 50 }, Warnings = [warning] },
            Portfolio = [new() { Name = "Gold ETF", AssetClass = "gold", WeightPct = 100 }],
        };
        var blocks = Results.Build(session, null).ToList();
        var said = blocks.FindIndex(b => b is Warning { Text: warning });
        Assert.Equal(said, blocks.FindLastIndex(b => b is Warning { Text: warning }));
        Assert.True(said > blocks.FindIndex(b => b is Section { Text: Results.PortfolioTitle }));
        Assert.True(said < blocks.FindIndex(b => b is SuggestedTable));
        // The warning naming debt is not mistaken for the reason debt is missing.
        Assert.Contains(blocks, b => b is Note { Text: "No debt here, though this goal's mix would hold some." });
        var text = Results.Export(session);
        Assert.True(text.IndexOf(warning, StringComparison.Ordinal) < text.IndexOf("Gold ETF", StringComparison.Ordinal), text);
        // With no portfolio to stand beside, it stays with the goal's other warnings.
        Assert.Contains(Results.Build(session with { Portfolio = [] }, null), b => b is Warning { Text: warning });
    }

    [Fact]
    public void The_suggested_portfolio_comes_first_grouped_with_subtotals_and_says_what_it_lacks()
    {
        var session = new SessionDetail
        {
            Status = "completed",
            FinalThesis = Legal.WithDisclaimer("Commentary."),
            GoalAssessment = new() { GoalLabel = "Wealth", HorizonYears = 10, IdealMix = new() { ["equity"] = 60, ["debt"] = 30, ["gold"] = 10 } },
            Portfolio =
            [
                new() { Name = "Gilt Fund", AssetClass = "debt", InstrumentType = "Mutual Funds", Ticker = "1", WeightPct = 30, AmountInr = 30000 },
                new() { Name = "Small Share", AssetClass = "equity", InstrumentType = "Stocks", Ticker = "S.NS", WeightPct = 10, AmountInr = 10000 },
                new() { Name = "A very long index fund name that has to wrap onto a second line", AssetClass = "equity", InstrumentType = "Mutual Funds", Ticker = "2", WeightPct = 60, GoalScore = 72.4, AmountInr = 60000 },
            ],
        };
        var blocks = Results.Build(session, null).ToList();
        var section = blocks.FindIndex(b => b is Section { Text: Results.PortfolioTitle });
        // Straight after the summary and before the report.
        Assert.True(section > blocks.FindIndex(b => b is Cards));
        Assert.True(section < blocks.FindIndex(b => b is Report));
        Assert.Equal(Results.PortfolioMeans, ((Section)blocks[section]).Subtitle);
        var table = blocks.OfType<SuggestedTable>().Single();
        Assert.Equal(["Equity", "Debt"], table.Classes.Select(c => c.Name));
        Assert.Equal((70d, "₹70,000"), (table.Classes[0].Percent, table.Classes[0].Amount));
        Assert.Equal([60d, 10d], table.Classes[0].Holdings.Select(h => h.Percent));
        Assert.Equal("Mutual Funds · goal fit 72", table.Classes[0].Holdings[0].Detail);
        Assert.Equal("₹1,00,000", table.Amount);
        Assert.Contains(blocks, b => b is Note { Text: var t } && t.StartsWith("No gold here, though this goal's mix would hold some.", StringComparison.Ordinal));
        var text = Results.Export(session);
        Assert.StartsWith($"# **{Results.PortfolioTitle}**\nWealth · ", text, StringComparison.Ordinal);
        Assert.Contains("**Equity: 70.0%, ₹70,000**", text, StringComparison.Ordinal);
        Assert.True(text.IndexOf("**Total, ₹1,00,000**", StringComparison.Ordinal) < text.IndexOf("Commentary.", StringComparison.Ordinal));
        Assert.EndsWith(Legal.DisclaimerWithoutAi, text.TrimEnd(), StringComparison.Ordinal);
        Assert.Equal(text.IndexOf(Results.PortfolioTitle, StringComparison.Ordinal), text.LastIndexOf(Results.PortfolioTitle, StringComparison.Ordinal));
        var none = Results.Build(session with { GoalAssessment = null }, null);
        Assert.Contains(none, b => b is Note { Text: "No gold here: this goal's mix holds none." });
    }

    [Fact]
    public void The_results_open_with_what_a_person_looks_for()
    {
        var session = new SessionDetail
        {
            Portfolio = [new() { AssetClass = "equity", WeightPct = 75 }, new() { AssetClass = "debt", WeightPct = 25 }],
            Backtest = new() { GoalOutcome = new() { ProbabilityOfTarget = 0.8, P50Inr = 900000, HorizonYears = 10 } },
        };
        var glance = Results.Build(session, null).OfType<Cards>().First();
        Assert.Equal(["Chance of reaching the goal", "Typical outcome"], glance.Items.Select(i => i.Title));
        // The mix is the coloured bar straight below the cards.
        Assert.Equal([("Equity", 75d), ("Debt", 25d)], Results.Build(session, null).OfType<Allocation>().First().Parts);
        Assert.Contains(Results.Build(session, null).OfType<Section>(), s => Look.Jump(s.Text) == "Portfolio");
        Assert.All(glance.Items.Take(2), i => Assert.EndsWith("before tax and costs", i.Small, StringComparison.Ordinal));
        var outcome = session.Backtest.GoalOutcome! with
        {
            AfterTax = new() { ProbabilityOfTarget = 0.6, Typical = new(900000, 20000, 80000, 800000) },
        };
        var taxed = Results.Build(session with { Backtest = new() { GoalOutcome = outcome } }, null).OfType<Cards>().First();
        Assert.Equal(("60%", "₹8,00,000"), (taxed.Items[0].Big, taxed.Items[1].Big));
        Assert.All(taxed.Items.Take(2), i => Assert.EndsWith("after tax and costs", i.Small, StringComparison.Ordinal));
        var multiple = Results.Build(session with { Backtest = new() { GoalOutcome = new() { P50Multiple = 2 } } }, null);
        Assert.Equal("2.00×", multiple.OfType<Cards>().First().Items[0].Big);
    }
}

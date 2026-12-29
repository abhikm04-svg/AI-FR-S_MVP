namespace AIFRS.Core.Tests;

public sealed class RatesTests(Engine engine) : IClassFixture<Engine>
{
    private static Rate Figure(string kind, double value, string source = "Reserve Bank of India") =>
        new(kind, kind == "inflation" ? "Consumer price inflation" : "RBI repo rate", value, "2026-11-30", source, false, false);

    private static RatesNow Now(double suggested) =>
        new([Figure("repo", 6), Figure("inflation", 6.17, "MoSPI")], 4, "31 March 2031", 10, suggested, 6.5);

    [Fact]
    public void Inflation_is_suggested_until_the_person_types_their_own()
    {
        var form = new ProfileForm();
        Assert.True(form.Suggest(Now(4.32)));
        Assert.Equal("4.32", form.Inflation);
        // The box echoing what it was given is not typing.
        form.Inflation = "4.32";
        Assert.True(form.Suggest(Now(4.4)));
        form.Inflation = "7";
        Assert.False(form.Suggest(Now(5)));
        Assert.Equal("7", form.Inflation);
        Assert.Equal(10, form.RateYears);
        form.Horizon = "3";
        Assert.Equal(3, form.RateYears);
        form.Horizon = "junk";
        Assert.Equal(10, form.RateYears);
    }

    [Fact]
    public void A_rate_typed_while_the_rates_loaded_is_kept()
    {
        var form = new ProfileForm();
        Assert.False(form.Suggest(Now(4.32), "7"));
        Assert.Equal("7", form.Inflation);
        var untouched = new ProfileForm();
        Assert.True(untouched.Suggest(Now(4.32), "4"));
        Assert.Equal("4.32", untouched.Inflation);
    }

    [Fact]
    public void A_suggestion_stays_within_what_the_form_takes()
    {
        var form = new ProfileForm();
        Assert.True(form.Suggest(Now(-1.2)));
        Assert.Equal("0", form.Inflation);
        Assert.DoesNotContain(form.Errors(), e => e.Contains("nflation", StringComparison.Ordinal));
        Assert.True(form.Suggest(Now(24)));
        Assert.Equal("20", form.Inflation);
        // Longer horizons are simulated for 40 years.
        form.Horizon = "50";
        Assert.Equal(40, form.RateYears);
    }

    [Fact]
    public void The_suggestion_and_each_rate_are_shown_with_date_and_source()
    {
        var basis = ProfileForm.InflationBasis(Now(4.32));
        Assert.Contains("4.32% a year over 10 years", basis, StringComparison.Ordinal);
        Assert.Contains("6.17% (MoSPI, 30 Nov 2026)", basis, StringComparison.Ordinal);
        Assert.Contains("4% official target", basis, StringComparison.Ordinal);
        Assert.Contains("the latest official figure", ProfileForm.InflationBasis(Now(4) with { Rates = [] }), StringComparison.Ordinal);
        var lines = ProfileForm.RateLines(Now(4));
        Assert.Contains("RBI repo rate: 6.00%. Reserve Bank of India, 30 Nov 2026.", lines, StringComparison.Ordinal);
        Assert.Contains("at most 6.50% a year over 10 years", lines, StringComparison.Ordinal);
    }

    [Fact]
    public void Typed_values_are_read_and_junk_is_said()
    {
        var (changes, error) = ProfileForm.RateChanges([("repo", "6.25"), ("inflation", " ")]);
        Assert.Equal(("", new RateChange("repo", 6.25)), (error, Assert.Single(changes)));
        (changes, error) = ProfileForm.RateChanges([("repo", "6.25"), ("ten_year", "soon")]);
        Assert.Empty(changes);
        Assert.Contains("\"soon\" is not a number", error, StringComparison.Ordinal);
    }

    [Fact]
    public void Results_and_the_saved_report_show_rates_real_returns_and_scenarios()
    {
        var session = new SessionDetail
        {
            Status = "completed",
            Rates = new([Figure("repo", 6) with { Old = true, NotUpdated = true }]),
            AfterInflation = new(5, 6.5, 4.25),
            Scenarios = new(
                [new("rates", 1, 0.9, 150000, 120000), new("inflation", -2, null, null, null)], ["A note."]),
        };

        var blocks = Results.Build(session, new Dictionary<string, List<PricePoint>>());
        var cells = blocks.OfType<Table>().SelectMany(t => t.Rows).SelectMany(r => r).ToList();
        Assert.Contains("Interest rates 1 point higher", cells);
        Assert.Contains("Inflation 2 points lower", cells);
        // The engine sends a chance as a fraction of one.
        Assert.Contains("90%", cells);
        Assert.Contains("₹1,20,000", cells);
        Assert.Contains(cells, c => c.Contains("(old: enter", StringComparison.Ordinal) && c.Contains("could not be downloaded", StringComparison.Ordinal));
        var text = Results.Export(session);
        Assert.Contains("- Interest rates 1 point higher: chance of the target 90%", text, StringComparison.Ordinal);
        Assert.Contains("portfolio's yearly return was 6.50% and the benchmark's 4.25%.", text, StringComparison.Ordinal);
        var alone = Results.Export(session with { AfterInflation = new(5, 6.5, null), Scenarios = null });
        Assert.Contains("return was 6.50%.", alone, StringComparison.Ordinal);
        Assert.DoesNotContain("If rates or inflation change", alone, StringComparison.Ordinal);
    }

    [Fact]
    public async Task The_engine_serves_rates_and_takes_typed_ones()
    {
        var shipped = await engine.Api.Rates(2);
        Assert.Equal(4, shipped.Rates.Count);
        var typed = await engine.Api.ChangeRates([new("repo", 6.25)]);
        Assert.Contains(typed.Rates, r => r is { Kind: "repo", Typed: true, ValuePct: 6.25 });
        var back = await engine.Api.ChangeRates([new("repo", null)]);
        Assert.DoesNotContain(back.Rates, r => r.Typed);
        await Assert.ThrowsAsync<ApiException>(() => engine.Api.ChangeRates([new("repo", 99)]));
    }
}

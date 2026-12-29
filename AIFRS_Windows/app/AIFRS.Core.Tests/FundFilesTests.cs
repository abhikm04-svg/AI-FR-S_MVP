using AIFRS.Core;
using Xunit;

namespace AIFRS.Core.Tests;

public class FundFilesTests
{
    private static readonly FundHouse Axis = new("Axis Mutual Fund", "https://www.axismf.com/statutory-disclosures", null);

    [Theory]
    [InlineData("http://www.axismf.com/")]
    [InlineData("file:///C:/Windows/System32/calc.exe")]
    [InlineData("ms-settings:")]
    [InlineData("www.axismf.com")]
    public void Only_an_https_address_becomes_a_link(string url) => Assert.Null(FundFiles.Link(url));

    [Fact]
    public void Each_unknown_fund_gets_its_houses_link_and_a_known_one_none()
    {
        var overlap = new Overlap
        {
            Funds =
            [
                new OverlapFund { Name = "Known", AsOf = "2026-11-30" },
                new OverlapFund { Name = "Axis Fund", UnknownBecause = "Why.", House = Axis.Name },
                new OverlapFund { Name = "Stranger", UnknownBecause = "Why." },
                new OverlapFund { Name = "NIFTYBEES (ETF)", UnknownBecause = "Not yet.", NoFile = true },
            ],
        };
        var unknown = FundFiles.Unknown(overlap, new FundHouses([Axis], []));
        Assert.Equal(["Axis Fund", "Stranger"], unknown.Select(u => u.Fund));
        Assert.Equal(Axis.Url, unknown[0].Link!.AbsoluteUri);
        Assert.Equal("https://www.amfiindia.com/", unknown[1].Link!.AbsoluteUri);
    }

    [Fact]
    public void A_file_can_be_opened_for_a_fund_too_small_to_show_in_the_percentage()
    {
        var overlap = new Overlap
        {
            Funds = [new OverlapFund { Name = "Tiny", UnknownBecause = "Why." }],
            UnknownPct = 0,
        };
        var blocks = Results.Build(new SessionDetail { Overlap = overlap }, history: null);
        Assert.Contains(blocks, b => b is HoldingsFiles);
    }

    [Fact]
    public void No_file_is_asked_for_a_fund_no_file_can_fill()
    {
        var overlap = new Overlap { Funds = [new OverlapFund { Name = "A (ETF)", UnknownBecause = "Not yet.", NoFile = true }] };
        Assert.DoesNotContain(Results.Build(new SessionDetail { Overlap = overlap }, history: null), b => b is HoldingsFiles);
    }

    [Fact]
    public void A_file_that_fills_nothing_is_not_a_success()
    {
        var seen = new OpenedFile([new OpenedScheme("Other", "2026-11-30", 2)], [], []) { Missing = ["Axis Fund"] };
        Assert.True(FundFiles.Usable(seen));
        Assert.True(FundFiles.FilledNothing(seen));
        Assert.Contains("Not in this file, or named differently in it: Axis Fund.", FundFiles.Summary(seen), StringComparison.Ordinal);
        Assert.False(FundFiles.FilledNothing(seen with { Filled = ["Axis Fund"] }));
        Assert.False(FundFiles.Usable(seen with { KeptNewer = ["Other"] }));
        var thin = seen with { Missing = [], Unusable = ["Axis Fund"] };
        Assert.True(FundFiles.FilledNothing(thin));
        Assert.Contains("too few shares to compare, so still unknown: Axis Fund.", FundFiles.Summary(thin), StringComparison.Ordinal);
    }

    [Fact]
    public void What_came_of_a_file_is_said_in_full()
    {
        var said = FundFiles.Summary(new OpenedFile(
            [new OpenedScheme("New Fund", "2026-11-30"), new OpenedScheme("Old Fund", "2026-09-30")],
            ["Odd Fund does not say which date its holdings are for"],
            ["Old Fund"]) { Used = true, Filled = ["New Fund"] });
        Assert.Equal(
            "Read from your file: New Fund (as on 30 Nov 2026, 0 holdings). A newer file is already held for: Old Fund. "
            + "Left out: Odd Fund does not say which date its holdings are for. Filled in: New Fund.",
            said);
    }

    [Fact]
    public void Houses_of_the_persons_funds_come_first_and_unknown_pages_last()
    {
        FundHouse Named(string name, bool held = false, bool known = true) => new(name, "https://example.invalid/", null) { Held = held, Known = known };
        var houses = new[] { Named("Alpha", held: true), Named("Beta"), Named("Gamma", known: false) };
        Assert.Equal(["Houses of your funds", "Fund houses' pages", "Page not known"], FundFiles.Grouped(houses, "").Select(g => g.Heading));
        var found = Assert.Single(FundFiles.Grouped(houses, " bet "));
        Assert.Equal("Beta", Assert.Single(found.Houses).Name);
        Assert.Empty(FundFiles.Grouped(houses, "zeta"));
    }
}

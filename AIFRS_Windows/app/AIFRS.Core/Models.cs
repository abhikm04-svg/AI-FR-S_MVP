using System.Text.Json;
using System.Text.Json.Serialization;

namespace AIFRS.Core;

// The backend's JSON, in snake_case. Names with digits are spelled out.

public sealed record SessionSummary(string Id, string Goal, string Status, DateTimeOffset CreatedAt)
{
    public double? HorizonYears { get; init; }
    public string? Risk { get; init; }
    public double? TargetInr { get; init; }

    /// <summary>The yearly return asked for, as chosen in the form.</summary>
    public string? TargetReturn { get; init; }

    /// <summary>The share of each asset class in the suggested portfolio; empty until there is one.</summary>
    public Dictionary<string, double> Mix { get; init; } = [];
}

public sealed record AssetMetrics
{
    public string Ticker { get; init; } = "";
    public string Name { get; init; } = "";
    public string InstrumentType { get; init; } = "";
    public string AssetClass { get; init; } = "";
    public double LastPriceInr { get; init; }
    [JsonPropertyName("return_1y_pct")] public double Return1yPct { get; init; }
    public double VolatilityPct { get; init; }
    public double SharpeRatio { get; init; }
    public string Trend { get; init; } = "";
    public string PeRatio { get; init; } = "N/A";
    public string Roe { get; init; } = "N/A";
    public double? CagrPct { get; init; }
    public double? SharpeHist { get; init; }
    public double? SortinoRatio { get; init; }
    public double? MaxDrawdownPct { get; init; }
    public double? AlphaPct { get; init; }
    public double? GoalScore { get; init; }
    public double? VolHistPct { get; init; }

    /// <summary>Below this many per cent of swings a year, a ratio of return to swings means nothing.</summary>
    public const double RatioFloorPct = 1;

    public const string FloorNote =
        "n/a: no ratio is shown where a price moves less than 1% a year, as dividing by almost nothing gives a meaningless number.";

    [JsonIgnore] private bool StillLately => VolatilityPct < RatioFloorPct;

    [JsonIgnore] private bool StillOverHistory => (VolHistPct ?? VolatilityPct) < RatioFloorPct;

    /// <summary>Over the last year.</summary>
    [JsonIgnore] public string Sharpe1Y => StillLately ? "n/a" : Format.Num(SharpeRatio);

    /// <summary>Over the whole price history, the one the lists and tables give.</summary>
    [JsonIgnore] public string Sharpe => StillOverHistory ? "n/a" : Format.Num(SharpeHist ?? SharpeRatio);

    [JsonIgnore] public string Sortino => StillOverHistory ? "n/a" : Format.Num(SortinoRatio);
}

public sealed record GoalAssessment
{
    public string GoalLabel { get; init; } = "";
    public double HorizonYears { get; init; }
    public Dictionary<string, double> IdealMix { get; init; } = [];
    public Dictionary<string, double> TargetMix { get; init; } = [];
    public double EffectiveMaxVolatilityPct { get; init; }
    public double GoalVolatilityCapPct { get; init; }
    public double UserVolatilityCapPct { get; init; }
    public double MaxDrawdownLimitPct { get; init; }
    public double MinHistoryYears { get; init; }
    public Dictionary<string, double> ScoreWeights { get; init; } = [];
    public int CandidatesConsidered { get; init; }
    public int CandidatesEligible { get; init; }
    public List<string> Constraints { get; init; } = [];
    public List<string> Warnings { get; init; } = [];
}

public sealed record Position
{
    public string Ticker { get; init; } = "";
    public string Name { get; init; } = "";
    public string AssetClass { get; init; } = "";
    public string InstrumentType { get; init; } = "";
    public double WeightPct { get; init; }
    public double? GoalScore { get; init; }
    public double? AmountInr { get; init; }
    public double? SipInr { get; init; }
}

public sealed record PortfolioStats
{
    public double TotalReturnPct { get; init; }
    public double CagrPct { get; init; }
    public double VolatilityPct { get; init; }
    public double SharpeRatio { get; init; }
    public double SortinoRatio { get; init; }
    public double CalmarRatio { get; init; }
    public double MaxDrawdownPct { get; init; }
    public long MaxDrawdownDays { get; init; }
    [JsonPropertyName("var_95_pct")] public double Var95Pct { get; init; }
    [JsonPropertyName("cvar_95_pct")] public double Cvar95Pct { get; init; }
}

public sealed record RelativeStats
{
    public double AlphaPct { get; init; }
    public double Beta { get; init; }
    public double TrackingErrorPct { get; init; }
    public double InformationRatio { get; init; }
    public double? UpCapture { get; init; }
    public double? DownCapture { get; init; }
    public double? Correlation { get; init; }
}

public sealed record CurvePoint(string Date, double Portfolio, double? Benchmark);

public sealed record YearReturn(int Year, double PortfolioPct, double? BenchmarkPct);

public sealed record GoalOutcome
{
    /// <summary>What is said where the target is no more than the money put in.</summary>
    public const string NoGrowthNeeded = "needs no growth";

    /// <summary>Whether a chance of reaching the target would say nothing.</summary>
    [JsonIgnore]
    public bool NeedsNoGrowth => TargetInr is { } target && (InvestedInr ?? StartValueInr) is { } putIn && target <= putIn;

    /// <summary>A chance of reaching the target, as it is shown.</summary>
    public string Chance(double? chance) => Chance(chance, NeedsNoGrowth);

    /// <summary>A certain one needs no growth; any other keeps its number, as money can be lost.</summary>
    public static string Chance(double? chance, bool needsNoGrowth)
    {
        var written = Format.FractionPct(chance);
        return !needsNoGrowth || chance is null ? written
            : written == "100%" ? NoGrowthNeeded
            : $"{written}, {NoGrowthNeeded}";
    }

    /// <summary>The yearly return of the middle simulation: what the money put in, when it was
    /// put in, would have had to earn to end where that one did.</summary>
    public double? TypicalYearlyPct()
    {
        var years = Math.Min(HorizonYears, 40);
        if (years <= 0 || P50Multiple <= 0)
        {
            return null;
        }

        if (MonthlySipInr is not { } monthly || InvestedInr is not { } invested)
        {
            return (Math.Pow(P50Multiple, 1 / years) - 1) * 100;
        }

        var months = Math.Max(1, (int)Math.Round(years * 12));
        var instalments = Enumerable.Range(0, months)
            .Select(m => monthly * Math.Pow(1 + ((StepUpPct ?? 0) / 100), m / 12))
            .ToList();
        var capital = Math.Max(0, invested - instalments.Sum());
        double Grown(double rate) =>
            (capital * Math.Pow(1 + rate, months / 12.0))
            + instalments.Select((paid, m) => paid * Math.Pow(1 + rate, (months - m) / 12.0)).Sum();
        var (low, high) = (-0.99, 10.0);
        for (var step = 0; step < 60; step++)
        {
            var middle = (low + high) / 2;
            (low, high) = Grown(middle) < P50Multiple * invested ? (middle, high) : (low, middle);
        }

        return low * 100;
    }

    public double HorizonYears { get; init; }
    public string TargetDescription { get; init; } = "";
    public double? ProbabilityOfTarget { get; init; }
    public double ProbabilityOfLoss { get; init; }
    [JsonPropertyName("p10_multiple")] public double P10Multiple { get; init; }
    [JsonPropertyName("p50_multiple")] public double P50Multiple { get; init; }
    [JsonPropertyName("p90_multiple")] public double P90Multiple { get; init; }
    public double? StartValueInr { get; init; }
    [JsonPropertyName("p10_inr")] public double? P10Inr { get; init; }
    [JsonPropertyName("p50_inr")] public double? P50Inr { get; init; }
    [JsonPropertyName("p90_inr")] public double? P90Inr { get; init; }
    public double? TargetInr { get; init; }
    public int Paths { get; init; }
    public double? HistoryReturnPct { get; init; }
    public double? AssumedReturnPct { get; init; }
    public double? MonthlySipInr { get; init; }
    public double? StepUpPct { get; init; }
    public double? InvestedInr { get; init; }
    public double? NeededForInr { get; init; }
    public double? NeededMonthlyInr { get; init; }
    public double? NeededMonthlyLikelyInr { get; init; }
    public double? InflationPct { get; init; }
    public bool TargetInTodaysMoney { get; init; }
    public double? TargetTodayInr { get; init; }
    [JsonPropertyName("p10_today_inr")] public double? P10TodayInr { get; init; }
    [JsonPropertyName("p50_today_inr")] public double? P50TodayInr { get; init; }
    [JsonPropertyName("p90_today_inr")] public double? P90TodayInr { get; init; }
    public AfterTax? AfterTax { get; init; }
}

/// <summary>One simulated outcome: before, less costs, less tax, is what is left.</summary>
public sealed record AfterCase(
    double BeforeInr, double CostsInr, double TaxInr, double AfterInr, double? AfterTodayInr = null);

public sealed record AfterTax
{
    public AfterCase Poor { get; init; } = new(0, 0, 0, 0);
    public AfterCase Typical { get; init; } = new(0, 0, 0, 0);
    public AfterCase Good { get; init; } = new(0, 0, 0, 0);
    public double? ProbabilityOfTarget { get; init; }
    public double ProbabilityOfLoss { get; init; }
}

public sealed record Rebalancing
{
    public double BeforeCagrPct { get; init; }
    public double AfterCostsCagrPct { get; init; }
    public double AfterTaxCagrPct { get; init; }
    public string RulesYear { get; init; } = "";
    public string RulesValidTo { get; init; } = "";
    public List<string> Assumptions { get; init; } = [];
}

public sealed record TaxChoice(
    double SlabPct, bool SlabChosen, double SurchargePct, double ExitLoadPct, double TradingCostPct);

public sealed record RuleResult
{
    public string Label { get; init; } = "";
    public double MeanExcessReturnPct { get; init; }
    public double HitRatePct { get; init; }
    public double RankCorrelation { get; init; }
    public double? DrawdownEdgePct { get; init; }
}

public sealed record ScreenValidation
{
    public int Periods { get; init; }
    public int AssetsPerPeriod { get; init; }
    public RuleResult GoalRule { get; init; } = new();
    public RuleResult SharpeRule { get; init; } = new();
    public int TopGroupSize { get; init; }
}

public sealed record OutOfSample
{
    public int Periods { get; init; }
    public string Start { get; init; } = "";
    public string End { get; init; } = "";
    public PortfolioStats Portfolio { get; init; } = new();
    public PortfolioStats? Benchmark { get; init; }
    public int PeriodsBeatingBenchmark { get; init; }
}

public sealed record Backtest
{
    public string Start { get; init; } = "";
    public string End { get; init; } = "";
    public double Years { get; init; }
    public string Rebalance { get; init; } = "";
    public string BenchmarkLabel { get; init; } = "";
    public PortfolioStats Portfolio { get; init; } = new();
    public PortfolioStats? Benchmark { get; init; }
    public RelativeStats? Relative { get; init; }
    public List<YearReturn> CalendarYears { get; init; } = [];
    public List<CurvePoint> Curve { get; init; } = [];
    public GoalOutcome? GoalOutcome { get; init; }
    public ScreenValidation? ScreenValidation { get; init; }
    public OutOfSample? OutOfSample { get; init; }
    public List<string> PortfolioNotes { get; init; } = [];
    public List<string> Limitations { get; init; } = [];
    public Rebalancing? Rebalancing { get; init; }
}

/// <summary>What an equity fund's published portfolio says about it, or why it does not.</summary>
public sealed record OverlapFund
{
    public string Name { get; init; } = "";
    public string? AsOf { get; init; }
    public bool Old { get; init; }
    public string? UnknownBecause { get; init; }
    /// <summary>The holdings come from a file the person opened.</summary>
    public bool Opened { get; init; }
    /// <summary>The fund house of a fund whose holdings are unknown.</summary>
    public string? House { get; init; }
    /// <summary>Opening a file cannot fill this fund in.</summary>
    public bool NoFile { get; init; }
}

public sealed record FundHouse(string Name, string Url, string? Note)
{
    /// <summary>One of the person's own funds is from this house.</summary>
    public bool Held { get; init; }

    /// <summary>The address is the house's own page.</summary>
    public bool Known { get; init; } = true;
}

public sealed record OpenedScheme(string Name, string? AsOf, int Securities = 0);

public sealed record FundHouses(List<FundHouse> Houses, List<OpenedScheme> Opened);

/// <summary>What a file holds, and whether it has been put to use.</summary>
public sealed record OpenedFile(List<OpenedScheme> Read, List<string> Refused, List<string> KeptNewer)
{
    /// <summary>The analysis's unknown funds that the file has, and those it has not.</summary>
    public List<string> Filled { get; init; } = [];
    public List<string> Missing { get; init; } = [];
    /// <summary>Unknown funds the file names but lists too little of to compare.</summary>
    public List<string> Unusable { get; init; } = [];
    public bool Used { get; init; }
}

public sealed record SharedStock
{
    public string Name { get; init; } = "";
    public double SmallerPct { get; init; }
}

public sealed record OverlapPair
{
    public string First { get; init; } = "";
    public string Second { get; init; } = "";
    public double? OverlapPct { get; init; }
    public List<SharedStock> LargestShared { get; init; } = [];
}

public sealed record LargeStock
{
    public string Name { get; init; } = "";
    public double PortfolioPct { get; init; }
    public double ThroughFundsPct { get; init; }
    public double HeldDirectlyPct { get; init; }
}

public sealed record Overlap
{
    public List<OverlapFund> Funds { get; init; } = [];
    public List<OverlapPair> Pairs { get; init; } = [];
    public List<LargeStock> LargestStocks { get; init; } = [];
    public double UnknownPct { get; init; }
    public List<string> Notes { get; init; } = [];
}

public sealed record SessionDetail
{
    public string Id { get; init; } = "";
    public string Goal { get; init; } = "";
    public string Status { get; init; } = "";
    public DateTimeOffset CreatedAt { get; init; }
    public string? ErrorMessage { get; init; }
    public List<AssetMetrics> AnalyzedMetrics { get; init; } = [];
    public string FinalThesis { get; init; } = "";
    public GoalAssessment? GoalAssessment { get; init; }
    public List<Position> Portfolio { get; init; } = [];
    public Backtest? Backtest { get; init; }
    public Overlap? Overlap { get; init; }

    public RatesUsed? Rates { get; init; }

    public AfterInflation? AfterInflation { get; init; }

    public Scenarios? Scenarios { get; init; }
    public string ReportSource { get; init; } = "";
}

public sealed record PricePoint(string Date, double Value);

public sealed record Progress(string SessionStatus, string? NodeStatus, string? FailedStep, string? ErrorMessage);

public sealed record ProviderInfo(
    string Id, string Name, string Model, string BaseUrl, bool HasKey, bool Ready, bool KeyTemporary = false);

public sealed record SettingsInfo(string? Provider, List<ProviderInfo> Providers);

public sealed record ProviderUpdate(string Id, string? Model = null, string? BaseUrl = null, string? Key = null);

public sealed record TestResult(bool Ok, string Message);

public sealed record ConnectStatus(string State, string? Message);

public sealed record IngestionRun(string Status, int Total, int Succeeded, int Failed, DateTimeOffset StartedAt, string? Error);

public sealed record IngestionInfo(int Schemes, IngestionRun? Run);

public sealed record NewSession(
    IReadOnlyList<string> Instruments,
    object Risk,
    string TargetReturn,
    string GoalType,
    double HorizonYears,
    double? Capital,
    double? TargetAmount,
    double? MonthlySip = null,
    double? StepUpPct = null,
    double? InflationPct = null,
    bool TargetInTodaysMoney = false,
    TaxChoice? Tax = null);

public static class Json
{
    public static JsonSerializerOptions Options { get; } = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        PropertyNameCaseInsensitive = true,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };
}

/// <summary>One official figure with its date and where it is from.</summary>
public sealed record Rate(
    string Kind, string Label, double ValuePct, string AsOf, string Source, bool Typed, bool Old, bool NotUpdated = false);

/// <summary>The rates an analysis was made with.</summary>
public sealed record RatesUsed(IReadOnlyList<Rate> Rates);

/// <summary>The rates as they stand, with what is suggested for a goal of so many years.</summary>
public sealed record RatesNow(
    IReadOnlyList<Rate> Rates, double TargetPct, string TargetUntil, double Years, double InflationPct,
    double DebtReturnPct);

public sealed record AfterInflation(double InflationPct, double PortfolioPct, double? BenchmarkPct);

public sealed record Scenario(
    string About, double ChangePoints, double? ProbabilityOfTarget, double? P50Inr, double? P50TodayInr);

public sealed record Scenarios(IReadOnlyList<Scenario> List, IReadOnlyList<string> Notes);

/// <summary>A newer value typed by the person; a null value goes back to the shipped one.</summary>
public sealed record RateChange(string Kind, double? ValuePct, string? AsOf = null);

using System.Globalization;

namespace AIFRS.Core;

public sealed record GoalOption(string Value, string Label, string Hint);

/// <summary>What the person asks for, and the same limits the backend enforces.</summary>
public sealed class ProfileForm
{
    public static IReadOnlyList<string> InstrumentOptions { get; } = ["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"];

    public static IReadOnlyList<string> RiskOptions { get; } =
        ["Ultra Conservative", "Conservative", "Moderate", "Aggressive", "Very Aggressive", "Speculative / High Alpha"];

    public static IReadOnlyList<string> ReturnOptions { get; } =
        [.. Enumerable.Range(6, 25).Select(n => n.ToString(CultureInfo.InvariantCulture)), "30+"];

    public static IReadOnlyList<GoalOption> GoalOptions { get; } =
    [
        new("emergency_fund", "Emergency fund", "Money you may need at short notice"),
        new("home_purchase", "Buying a home", "A fixed purchase date; protect the down payment"),
        new("child_education", "Child's education", "A fixed future bill; de-risk as fees come due"),
        new("retirement", "Retirement", "Long accumulation, equity-led while decades remain"),
        new("wealth_creation", "Wealth creation", "No deadline; long-run growth"),
        new("regular_income", "Regular income", "Steady, low-drama returns to draw from"),
    ];

    private const double CapitalMax = 1e11;
    private const double TargetMax = 1e12;
    private const double SipMax = 1e9;
    private const double StepUpMax = 50;
    private const double InflationMax = 20;
    private const double LongestSimulated = 40;
    private const double ExitLoadMax = 5;
    private const double TradingCostMax = 2;
    private const string HighestSlab = "30";

    /// <summary>The slab left unchosen: the highest is then used, and labelled as assumed.</summary>
    public const string NoSlab = "Not chosen (30% is used)";

    public static IReadOnlyList<string> SlabOptions { get; } = [NoSlab, "0", "5", "10", "15", "20", "25", HighestSlab];

    public static IReadOnlyList<string> SurchargeOptions { get; } = ["0", "10", "15", "25"];

    /// <summary>Where the rate the form starts with comes from.</summary>
    public const string InflationSource =
        "4% is the Government of India's consumer price inflation target for April 2026 to March 2031 "
        + "(notified 25 March 2026). It is a target, not a forecast. Consumer prices rose 6.17% in the year to "
        + "November 2026 (MoSPI, provisional), and education and healthcare costs can differ again. "
        + "Change the rate to suit your goal.";

    public List<string> Instruments { get; } = ["Stocks", "Mutual Funds/ETFs"];
    public bool RiskIsRange { get; set; }
    public string Risk { get; set; } = "Moderate";
    public string RiskFrom { get; set; } = "Conservative";
    public string RiskTo { get; set; } = "Moderate";
    public string TargetReturn { get; set; } = "12";
    public string GoalType { get; set; } = "wealth_creation";
    public string Horizon { get; set; } = "10";
    public string Capital { get; set; } = "";
    public string TargetAmount { get; set; } = "";
    public string MonthlySip { get; set; } = "";
    public string StepUp { get; set; } = "";
    public string Inflation { get; set; } = "4";
    public bool TargetInTodaysMoney { get; set; }
    public bool ShowAfterTax { get; set; } = true;
    public string Slab { get; set; } = NoSlab;
    public string Surcharge { get; set; } = "0";
    public string ExitLoad { get; set; } = "1";
    public string TradingCost { get; set; } = "0.1";

    /// <summary>The target in the other kind of rupees, shown before a run; empty until it can be worked out.</summary>
    public string InflationHint
    {
        get
        {
            if (Number(TargetAmount) is not (> 0 and <= TargetMax) || Number(Horizon) is not (>= 0.5 and <= 50)
                || Number(Inflation) is not (>= 0 and <= InflationMax))
            {
                return "";
            }

            var amount = Number(TargetAmount)!.Value;
            var years = Math.Min(Number(Horizon)!.Value, LongestSimulated);
            var rate = Number(Inflation)!.Value;
            var factor = Math.Pow(1 + (rate / 100), years);
            var when = $"in {Format.Years(years)}";
            var at = $"at {rate.ToString("0.##", CultureInfo.InvariantCulture)}% inflation a year";
            return TargetInTodaysMoney
                ? $"{Format.Inr(amount)} in today's rupees is about {Format.Inr(amount * factor)} {when} {at}. The chance is worked out for {Format.Inr(amount * factor)}."
                : $"{Format.Inr(amount)} {when} is worth about {Format.Inr(amount / factor)} in today's rupees {at}. If you meant today's rupees, tick the box: the target becomes about {Format.Inr(amount * factor)}.";
        }
    }

    public string GoalHint => GoalOptions.First(g => g.Value == GoalType).Hint;

    public void Toggle(string instrument, bool chosen)
    {
        Instruments.Remove(instrument);
        if (chosen)
        {
            Instruments.Add(instrument);
        }
    }

    /// <summary>What is wrong, in order of the fields; empty when the form can be sent.</summary>
    public IReadOnlyList<string> Errors()
    {
        var errors = new List<string>();
        if (Instruments.Count == 0)
        {
            errors.Add("Select at least one investment type.");
        }

        if (RiskIsRange && IndexOf(RiskFrom) > IndexOf(RiskTo))
        {
            errors.Add("The range must run from the lower risk level to the higher one.");
        }

        if (Number(Horizon) is not (>= 0.5 and <= 50))
        {
            errors.Add("Enter a horizon between 0.5 and 50 years.");
        }

        Amount(Capital, CapitalMax, errors);
        Amount(TargetAmount, TargetMax, errors);
        Amount(MonthlySip, SipMax, errors);
        if (Number(StepUp) is { } step && Math.Abs((step * 100) - Math.Round(step * 100)) > 1e-6)
        {
            errors.Add("Enter the yearly step-up with at most two decimals.");
        }

        if (Number(MonthlySip) is { } monthly && monthly % 1 != 0)
        {
            errors.Add("Enter the monthly investment in whole rupees.");
        }

        if (!string.IsNullOrWhiteSpace(StepUp) && Number(StepUp) is not (>= 0 and <= StepUpMax))
        {
            errors.Add("Enter a yearly step-up between 0 and 50 per cent, or leave it blank.");
        }

        if (!string.IsNullOrWhiteSpace(Inflation)
            && (Number(Inflation) is not (>= 0 and <= InflationMax)
                || Math.Abs((Number(Inflation)!.Value * 100) - Math.Round(Number(Inflation)!.Value * 100)) > 1e-6))
        {
            errors.Add("Enter an inflation rate between 0 and 20 per cent, with at most two decimals, or leave it blank.");
        }

        if (TargetInTodaysMoney && (string.IsNullOrWhiteSpace(TargetAmount) || string.IsNullOrWhiteSpace(Inflation)))
        {
            errors.Add("Enter a target amount and an inflation rate to use today's rupees.");
        }

        if (ShowAfterTax && Number(ExitLoad) is not (>= 0 and <= ExitLoadMax))
        {
            errors.Add("Enter an exit load between 0 and 5 per cent.");
        }

        if (ShowAfterTax && Number(TradingCost) is not (>= 0 and <= TradingCostMax))
        {
            errors.Add("Enter trading costs between 0 and 2 per cent.");
        }

        return errors;
    }

    public NewSession Request() => new(
        [.. InstrumentOptions.Where(Instruments.Contains)],
        RiskIsRange ? new[] { RiskFrom, RiskTo } : Risk,
        TargetReturn,
        GoalType,
        Number(Horizon)!.Value,
        Number(Capital),
        Number(TargetAmount),
        Number(MonthlySip),
        Number(StepUp),
        Number(Inflation),
        TargetInTodaysMoney,
        ShowAfterTax
            ? new TaxChoice(
                Number(Slab == NoSlab ? HighestSlab : Slab)!.Value,
                Slab != NoSlab,
                Number(Surcharge)!.Value,
                Number(ExitLoad)!.Value,
                Number(TradingCost)!.Value)
            : null);

    private static int IndexOf(string risk) => RiskOptions.ToList().IndexOf(risk);

    internal static double? Number(string text) =>
        double.TryParse(
            text.Replace(",", "", StringComparison.Ordinal).Trim(), NumberStyles.Float, CultureInfo.InvariantCulture,
            out var value) && double.IsFinite(value)
            ? value
            : null;

    private static void Amount(string text, double max, List<string> errors)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return;
        }

        if (Number(text) is not > 0)
        {
            errors.Add("Enter an amount greater than zero, or leave it blank.");
        }
        else if (Number(text) > max)
        {
            errors.Add($"Amount is too large (maximum {Format.Inr(max)}).");
        }
    }
}

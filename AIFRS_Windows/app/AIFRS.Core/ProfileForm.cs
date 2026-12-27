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
        Number(StepUp));

    private static int IndexOf(string risk) => RiskOptions.ToList().IndexOf(risk);

    private static double? Number(string text) =>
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

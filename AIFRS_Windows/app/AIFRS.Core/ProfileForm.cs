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

    // Gold is ticked because most goals' mix holds some; left unticked, none is considered.
    public List<string> Instruments { get; } = ["Stocks", "Mutual Funds/ETFs", "Gold/Commodities"];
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

    /// <summary>What the box was last filled with; anything else in it was typed by the person.</summary>
    private string? _inflationStart = "4";

    /// <summary>Puts in the rate an earlier analysis was made with, as the person's own.</summary>
    public void KeepInflation(string value)
    {
        Inflation = value;
        _inflationStart = null;
    }

    /// <summary>The years the suggested figures are asked for.</summary>
    public double RateYears => Number(Horizon) is { } years && years is >= 0.5 and <= 50 ? Math.Min(years, LongestSimulated) : 10;

    /// <summary>Fills the inflation box from the latest official figure, unless the person has changed it.</summary>
    public bool Suggest(RatesNow rates)
    {
        if (Inflation != _inflationStart)
        {
            return false;
        }

        Inflation = _inflationStart = Math.Clamp(rates.InflationPct, 0, 20).ToString("0.##", CultureInfo.InvariantCulture);
        return true;
    }

    /// <summary>The same, for a box that may have been typed in while the rates were loading.</summary>
    public bool Suggest(RatesNow rates, string inBox)
    {
        Inflation = inBox;
        return Suggest(rates);
    }

    /// <summary>How the suggested inflation was worked out.</summary>
    public static string InflationBasis(RatesNow rates)
    {
        var latest = rates.Rates.FirstOrDefault(r => r.Kind == "inflation");
        var from = latest is null
            ? "the latest official figure"
            : $"the latest figure, {Format.Pct(latest.ValuePct, 2)} ({Results.Dated(latest)}),";
        return $"{Format.Pct(rates.InflationPct, 2)} a year over {Format.Years(rates.Years)} starts from {from} "
            + $"and eases to the {Format.Pct(rates.TargetPct, 0)} official target (to {rates.TargetUntil}) within three years. "
            + "It is not a forecast, and education and healthcare costs can differ. Change the rate to suit your goal.";
    }

    /// <summary>The rates as they stand, one line each.</summary>
    public static string RateLines(RatesNow rates) => string.Join(
        "\n",
        rates.Rates.Select(r => $"{r.Label}: {Format.Pct(r.ValuePct, 2)}. {Results.Dated(r)}.")
            .Append($"Debt is assumed to earn at most {Format.Pct(rates.DebtReturnPct, 2)} a year over {Format.Years(rates.Years)}, "
                + "moving from today's bond yield to a long-run assumption."));

    /// <summary>The values typed over the shipped ones, or why one cannot be read.</summary>
    public static (IReadOnlyList<RateChange> Changes, string Error) RateChanges(
        IReadOnlyList<(string Kind, string Text)> typed)
    {
        var changes = new List<RateChange>();
        foreach (var (kind, text) in typed.Where(t => !string.IsNullOrWhiteSpace(t.Text)))
        {
            if (Number(text) is not { } value)
            {
                return ([], $"\"{text}\" is not a number.");
            }

            changes.Add(new RateChange(kind, value));
        }

        return (changes, "");
    }

    /// <summary>What a typed rate changes.</summary>
    public const string RatesNote =
        "Interest rates come with the app and are not downloaded. Type newer official figures here, dated today. "
        + "The calculations use the bond yield and inflation; the repo rate and Treasury bill yield you type are only shown.";

    /// <summary>The rates that can be typed over, with their names.</summary>
    public static IReadOnlyList<(string Kind, string Label)> RateKinds { get; } =
    [
        ("repo", "RBI repo rate (%)"),
        ("treasury_bill", "91-day Treasury bill (%)"),
        ("ten_year", "10-year bond yield (%)"),
        ("inflation", "Inflation now (%)"),
    ];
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

    /// <summary>Says when the target is no more than the money that would be put in, or "".</summary>
    public string TargetNote
    {
        get
        {
            if (Number(TargetAmount) is not > 0 || Number(Horizon) is not (>= 0.5 and <= 50))
            {
                return "";
            }

            var years = Math.Min(Number(Horizon)!.Value, LongestSimulated);
            var target = Number(TargetAmount)!.Value;
            if (TargetInTodaysMoney)
            {
                target *= Math.Pow(1 + ((Number(Inflation) ?? 0) / 100), years);
            }

            var paid = Number(Capital) ?? 0;
            var monthly = Number(MonthlySip) ?? 0;
            var step = 1 + ((Number(StepUp) ?? 0) / 100);
            for (var month = 0; month < Math.Round(years * 12); month++)
            {
                paid += monthly * Math.Pow(step, month / 12);
            }

            return target <= paid
                ? $"Your target, {Format.Inr(target)}, is no more than the {Format.Inr(paid)} you would put in, so reaching it needs no growth. Check the amounts."
                : "";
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

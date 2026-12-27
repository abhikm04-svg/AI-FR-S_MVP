using System.Globalization;
using System.Text.Json;

namespace AIFRS.Core;

/// <summary>The values the sliders hold.</summary>
public sealed record WhatIfValues(
    double? Capital, double? MonthlySip, double? StepUpPct, double HorizonYears, string Risk);

/// <summary>What an analysis was asked with, as far as the form needs it back.</summary>
public sealed record AskedPrefs
{
    public List<string> Instruments { get; init; } = [];
    public JsonElement Risk { get; init; }
    public string TargetReturn { get; init; } = "12";
    public string? GoalType { get; init; }
    public double? TargetAmount { get; init; }
    public double? InflationPct { get; init; }
    public bool TargetInTodaysMoney { get; init; }
    public TaxChoice? Tax { get; init; }
}

public sealed record WhatIfStart
{
    public WhatIfValues Values { get; init; } = new(null, null, null, 10, "Moderate");
    public List<string> RiskLevels { get; init; } = [];
    public string? RiskUnavailable { get; init; }
    public List<string> Notes { get; init; } = [];
    public AskedPrefs UserPrefs { get; init; } = new();
}

public sealed record WhatIfAnswer
{
    public GoalOutcome? GoalOutcome { get; init; }
    public Dictionary<string, double> Mix { get; init; } = [];
    public List<string> Notes { get; init; } = [];
}

/// <summary>A slider counted in steps from where the analysis stood, so that untouched it holds exactly
/// that value and the arrow keys move by one useful step.</summary>
public sealed class WhatIfSlider(
    string id, string label, double start, double step, double lowest, double highest, Func<double, string> text)
{
    public string Id { get; } = id;
    public string Label { get; } = label;
    public int Lowest { get; } = -(int)Math.Ceiling((start - lowest) / step);
    public int Highest { get; } = (int)Math.Ceiling((highest - start) / step);
    public int Position { get; set; }
    public double Value => Position == 0 ? start : Math.Clamp(start + (Position * step), lowest, highest);

    /// <summary>Also what a screen reader says.</summary>
    public string Header => $"{Label}: {text(Value)}";
}

/// <summary>The what-if sliders of one analysis, and which of their answers is the latest.</summary>
public sealed class WhatIfModel
{
    private const double CapitalMax = 1e11;
    private const double SipMax = 1e9;
    private const double MostYears = 50;
    private readonly WhatIfStart _start;
    private int _asked;

    public WhatIfModel(WhatIfStart start)
    {
        _start = start;
        var values = start.Values;
        var capital = values.Capital ?? 0;
        var sip = values.MonthlySip ?? 0;
        Capital = new(
            "WhatIfCapital", "Starting amount", capital, capital > 0 ? Round(capital / 20, 1000) : 50000,
            0, Math.Min(Math.Max(capital * 3, 2_000_000), CapitalMax), v => Format.Inr(v));
        Sip = new(
            "WhatIfSip", "Monthly investment", sip, sip > 0 ? Round(sip / 10, 500) : 1000,
            0, Math.Min(Math.Max(sip * 3, 100_000), SipMax), v => Format.Inr(v));
        StepUp = new("WhatIfStepUp", "Yearly step-up", values.StepUpPct ?? 0, 1, 0, 50, v => v.ToString("0.##", CultureInfo.InvariantCulture) + "%");
        Years = new(
            "WhatIfYears", "Years", values.HorizonYears, 0.5, 0.5,
            Math.Min(Math.Max(values.HorizonYears, 40), MostYears), Format.Years);
        var levels = start.RiskLevels;
        Risk = new(
            "WhatIfRisk", "Risk level", Math.Max(levels.IndexOf(values.Risk), 0), 1, 0,
            Math.Max(levels.Count - 1, 0), v => levels.Count > 0 ? levels[(int)v] : values.Risk);
    }

    public WhatIfSlider Capital { get; }
    public WhatIfSlider Sip { get; }
    public WhatIfSlider StepUp { get; }
    public WhatIfSlider Years { get; }
    public WhatIfSlider Risk { get; }
    public IReadOnlyList<WhatIfSlider> Sliders => [Capital, Sip, StepUp, Years, Risk];
    public string? RiskUnavailable => _start.RiskUnavailable;

    private IReadOnlyDictionary<string, double>? _ownMix;

    /// <summary>Why a risk level that was moved to changes nothing, or null. The first answer, with the
    /// slider at rest, gives the mix to compare with.</summary>
    public string? SameMix(WhatIfAnswer answer)
    {
        if (Risk.Position == 0)
        {
            _ownMix = answer.Mix;
            return null;
        }

        var same = _ownMix is { } own && own.Count == answer.Mix.Count
            && own.All(part => answer.Mix.TryGetValue(part.Key, out var other) && Math.Abs(other - part.Value) < 0.005);
        return same
            ? $"{_start.RiskLevels[(int)Risk.Value]} gives the same mix as {_start.Values.Risk} here: your goal sets this mix, so this risk level changes nothing."
            : null;
    }

    public WhatIfValues Values => new(
        Capital.Position == 0 ? _start.Values.Capital : Capital.Value,
        Sip.Position == 0 ? _start.Values.MonthlySip : Math.Round(Sip.Value),
        StepUp.Position == 0 ? _start.Values.StepUpPct : StepUp.Value,
        Years.Value,
        Risk.Position == 0 ? _start.Values.Risk : _start.RiskLevels[(int)Risk.Value]);

    /// <summary>Numbers a question, so that an answer overtaken by a later one can be dropped.</summary>
    public int Ask() => ++_asked;

    public bool IsLatest(int question) => question == _asked;

    /// <summary>The form for a full analysis with the values the sliders show.</summary>
    public ProfileForm Form()
    {
        var asked = _start.UserPrefs;
        var values = Values;
        var form = new ProfileForm
        {
            TargetReturn = asked.TargetReturn,
            GoalType = ProfileForm.GoalOptions.Any(g => g.Value == asked.GoalType) ? asked.GoalType! : "wealth_creation",
            Horizon = Number(values.HorizonYears),
            Capital = values.Capital is > 0 ? Number(values.Capital) : "",
            TargetAmount = Number(asked.TargetAmount),
            MonthlySip = values.MonthlySip is > 0 ? Number(values.MonthlySip) : "",
            StepUp = values.StepUpPct is > 0 ? Number(values.StepUpPct) : "",
            TargetInTodaysMoney = asked.TargetInTodaysMoney,
            ShowAfterTax = asked.Tax is not null,
        };
        form.KeepInflation(Number(asked.InflationPct));
        form.Instruments.Clear();
        form.Instruments.AddRange(asked.Instruments);
        if (asked.Tax is { } tax)
        {
            form.Slab = tax.SlabChosen ? Number(tax.SlabPct) : ProfileForm.NoSlab;
            form.Surcharge = Number(tax.SurchargePct);
            form.ExitLoad = Number(tax.ExitLoadPct);
            form.TradingCost = Number(tax.TradingCostPct);
        }

        // A range stays a range while the risk slider has not been moved.
        if (Risk.Position == 0 && asked.Risk.ValueKind == JsonValueKind.Array)
        {
            form.RiskIsRange = true;
            form.RiskFrom = asked.Risk[0].GetString()!;
            form.RiskTo = asked.Risk[1].GetString()!;
        }
        else
        {
            form.Risk = values.Risk;
        }

        return form;
    }

    /// <summary>In full, so that a value nobody moved reaches the new analysis unchanged.</summary>
    private static string Number(double? value) => value?.ToString(CultureInfo.InvariantCulture) ?? "";

    /// <summary>A step with one leading digit, and no smaller than <paramref name="least"/>.</summary>
    private static double Round(double amount, double least)
    {
        var unit = Math.Pow(10, Math.Floor(Math.Log10(Math.Max(amount, 1))));
        return Math.Max(Math.Round(amount / unit) * unit, least);
    }
}

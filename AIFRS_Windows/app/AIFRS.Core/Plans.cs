using System.Globalization;

namespace AIFRS.Core;

public sealed record PlanListed(
    string Id, string Name, string Start, string GoalDate, string? LastEntry, bool Due);

public sealed record PlanList(IReadOnlyList<PlanListed> Plans, bool Reminders);

public sealed record PlanPoint(string Date, double Poor, double Typical, double Good);

/// <summary>What the investments were worth on a day, and what had been put in.</summary>
public sealed record EntryValues(string Date, double Value, double Invested);

public sealed record PlanEntry(long Id, string Date, double Value, double Invested);

public sealed record PlanStanding(string Status, double? Chance, double YearsLeft, string AsOf);

public sealed record Plan
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    public string Start { get; init; } = "";
    public string GoalDate { get; init; } = "";
    public double TargetInr { get; init; }
    public double StartChance { get; init; }
    public double? StartChanceAfterTax { get; init; }
    public bool NeedsNoGrowth { get; init; }
    public double MonthlySip { get; init; }
    public double StepUpPct { get; init; }
    public List<PlanPoint> Range { get; init; } = [];
    public List<PlanEntry> Entries { get; init; } = [];
    public PlanStanding? Standing { get; init; }
    public string Rule { get; init; } = "";
}

/// <summary>What the plan screens say. It reports where a plan stands, never what to do.</summary>
public static class Plans
{
    public static string Status(string status) => status switch
    {
        "ahead" => "Ahead",
        "on_track" => "On track",
        "behind" => "Behind",
        "met" => "Goal date reached: target met",
        "not_met" => "Goal date reached: target not met",
        "passed" => "The goal date has passed",
        _ => status,
    };

    /// <summary>The first line of the screen, also read out by a screen reader.</summary>
    public static string Summary(Plan plan) => plan.Standing is not { } standing
        ? "Enter what your investments are worth to see where this plan stands."
        : standing.Chance is { } chance
            ? $"{Status(standing.Status)}. Chance of reaching the target from the value of {Format.Day(standing.AsOf)}: "
                + $"{Format.FractionPct(chance)} before tax and costs, with {Format.Years(Math.Round(standing.YearsLeft, 2))} left from that date."
            : standing.Status == "passed"
                ? $"{Status(standing.Status)}. The last value entered is from {Format.Day(standing.AsOf)}: "
                    + "enter one dated on or after the goal date to see whether the target was met."
                : $"{Status(standing.Status)}, judged by the value of {Format.Day(standing.AsOf)}.";

    public static IReadOnlyList<Block> Build(Plan plan)
    {
        var sip = plan.MonthlySip > 0
            ? Format.Inr(plan.MonthlySip) + (plan.StepUpPct > 0 ? $", rising {Format.Pct(plan.StepUpPct, 2)} a year" : "")
            : "None";
        List<(string, string)> facts =
        [
            ("Target", Format.Inr(plan.TargetInr)), ("Goal date", Format.Day(plan.GoalDate)), ("Plan started", Format.Day(plan.Start)),
            ("Monthly investment in the plan", sip),
            ("Chance when the plan started, before tax and costs", GoalOutcome.Chance(plan.StartChance, plan.NeedsNoGrowth)),
        ];
        // The figure the report led with, so that the two are not taken to disagree.
        if (plan.StartChanceAfterTax is { } taxed)
        {
            facts.Add(("The same after tax and costs, as the report showed", GoalOutcome.Chance(taxed, plan.NeedsNoGrowth)));
        }

        var blocks = new List<Block>
        {
            new Facts(facts),
            new Note(plan.Rule),
            new Section("Progress", "Your values against the plan's simulated poor, typical and good outcomes"),
        };

        List<(string, IReadOnlyList<PricePoint>)> series =
        [
            ("Good", Line(plan.Range.Select(p => (p.Date, p.Good)))),
            ("Typical", Line(plan.Range.Select(p => (p.Date, p.Typical)))),
            ("Poor", Line(plan.Range.Select(p => (p.Date, p.Poor)))),
            ("Your values", Line(plan.Entries.Select(e => (e.Date, e.Value)))),
        ];
        blocks.Add(new LineChart("Your values against the plan's range", series, Dotted: "Your values", Rupees: true));

        // The same as text: the range a year apart, and every entry.
        var years = plan.Range.Where((_, month) => month % 12 == 11 || month == plan.Range.Count - 1);
        blocks.Add(new Table(
            ["By", "Poor", "Typical", "Good"],
            [.. years.Select(p => (IReadOnlyList<string>)[Format.Day(p.Date), Format.Inr(p.Poor), Format.Inr(p.Typical), Format.Inr(p.Good)])]));
        if (plan.Entries.Count > 0)
        {
            blocks.Add(new Table(
                ["Date", "Worth", "Put in", "Gain"],
                [.. plan.Entries.Select(e => (IReadOnlyList<string>)
                    [Format.Day(e.Date), Format.Inr(e.Value), Format.Inr(e.Invested), Format.Inr(e.Value - e.Invested)])]));
        }

        blocks.Add(new Note("Simulated outcomes are not forecasts, and are before tax and costs."));
        blocks.Add(new Note(Legal.Disclaimer));
        return blocks;
    }

    /// <summary>What to say on opening, or null when no check-in is due.</summary>
    public static string? Reminder(PlanList list)
    {
        var due = list.Plans.Where(p => p.Due).Select(p => p.Name).ToList();
        return due.Count == 0
            ? null
            : $"A check-in is due for: {string.Join(", ", due)}. Open Plans to record what your investments are worth.";
    }

    /// <summary>Reads what was typed, or says what is wrong with it.</summary>
    public static (EntryValues? Entry, string? Error) Entry(string date, string value, string invested)
    {
        // As the screens write it, or as the engine does.
        if (!DateOnly.TryParseExact(date.Trim(), ["d MMM yyyy", "yyyy-MM-dd"], CultureInfo.InvariantCulture, DateTimeStyles.None, out var day))
        {
            return (null, "Enter the date like 31 Mar 2027.");
        }

        return ProfileForm.Number(value) is { } worth && ProfileForm.Number(invested) is { } put
            ? (new EntryValues(day.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture), worth, put), null)
            : (null, "Enter what your investments are worth and what you have put in, in rupees.");
    }

    private static IReadOnlyList<PricePoint> Line(IEnumerable<(string Date, double Value)> points) =>
        [.. points.Select(p => new PricePoint(p.Date, p.Value))];
}

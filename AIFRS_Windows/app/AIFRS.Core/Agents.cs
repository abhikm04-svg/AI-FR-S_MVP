namespace AIFRS.Core;

public enum StepState
{
    Pending,
    Active,
    Done,
    Error,
}

public sealed record Agent(string Step, string Name, string Role, string Description);

/// <summary>The four steps of a run, shown as progress cards.</summary>
public static class Agents
{
    public static IReadOnlyList<Agent> All { get; } =
    [
        new("researcher", "Chanakya", "Market Researcher", "Scanning NSE stocks, ETFs and mutual funds…"),
        new("analyst", "Aryabhata", "Financial Analyst", "Screening candidates against your goal, horizon and risk limits…"),
        new("backtester", "Ramanujan", "Backtest Analyst", "Building the illustrative portfolio and testing it against its history…"),
        new("reporter", "Tagore", "Report Writer", "Writing the report…"),
    ];

    private static readonly Dictionary<string, int> Active = new()
    {
        ["researching"] = 0,
        ["analyzing"] = 1,
        ["backtesting"] = 2,
        ["reporting"] = 3,
    };

    /// <summary>What to expect, said without a promise.</summary>
    public const string Expect =
        "Most of the time goes on fetching prices, so a run can take a few minutes, longer the first time. "
        + "One that takes too long is stopped. You can leave this screen and come back from History.";

    /// <summary>Where a run has got to and how long it has been going.</summary>
    public static string Where(IReadOnlyList<StepState> states, TimeSpan passed)
    {
        var done = states.Count(s => s == StepState.Done);
        var minutes = (int)Math.Max(0, passed.TotalMinutes);
        var seconds = passed < TimeSpan.Zero ? 0 : passed.Seconds;
        return $"Step {Math.Min(done + 1, All.Count)} of {All.Count} · {minutes}:{seconds:00} so far";
    }

    /// <summary>One state for each of <see cref="All"/>.</summary>
    public static IReadOnlyList<StepState> States(Progress? progress)
    {
        var status = progress?.SessionStatus ?? "pending";
        if (status is "pending" or Follower.Lost)
        {
            return [.. All.Select(_ => StepState.Pending)];
        }

        if (status == "completed" || progress!.NodeStatus == "done")
        {
            return [.. All.Select(_ => StepState.Done)];
        }

        int at;
        StepState current;
        if (status == "failed" || progress.NodeStatus == "error")
        {
            at = All.ToList().FindIndex(a => a.Step == progress.FailedStep);
            current = StepState.Error;
            if (at < 0)
            {
                return [.. All.Select(_ => StepState.Pending)];
            }
        }
        else
        {
            at = Active.GetValueOrDefault(progress.NodeStatus ?? "");
            current = StepState.Active;
        }

        return [.. All.Select((_, i) => i < at ? StepState.Done : i == at ? current : StepState.Pending)];
    }
}

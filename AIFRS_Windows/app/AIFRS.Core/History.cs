namespace AIFRS.Core;

/// <summary>What the list of past analyses says about each.</summary>
public static class History
{
    /// <summary>The number of analyses past which a box to narrow the list is worth its room.</summary>
    public const int FilterFrom = 8;

    public static string Status(string status) => status switch
    {
        "completed" => "Completed",
        "running" => "Running",
        "failed" => "Stopped",
        _ => "Not started",
    };

    /// <summary>Horizon, risk and target, with the mix the analysis arrived at.</summary>
    public static string Asked(SessionSummary session)
    {
        var parts = new List<string>();
        if (session.HorizonYears is { } years)
        {
            parts.Add(Format.Years(years));
        }

        if (session.Risk is { Length: > 0 } risk)
        {
            parts.Add(risk + " risk");
        }

        parts.Add(session switch
        {
            { TargetInr: { } target } => "target " + Format.Inr(target),
            { TargetReturn: "30+" } => "over 30% a year",
            { TargetReturn: { Length: > 0 } rate } => rate + "% a year",
            _ => "no target",
        });
        var mix = string.Join(", ", Results.MixParts
            .Where(session.Mix.ContainsKey)
            .Select(kind => $"{(kind == "cash" ? "not invested" : kind)} {Format.Pct(session.Mix[kind], 0)}"));
        if (mix.Length > 0)
        {
            parts.Add(mix);
        }

        return string.Join(" · ", parts);
    }

    public static bool Matches(SessionSummary session, string words) =>
        $"{session.Goal} {Status(session.Status)} {Asked(session)}"
            .Contains(words.Trim(), StringComparison.OrdinalIgnoreCase);
}

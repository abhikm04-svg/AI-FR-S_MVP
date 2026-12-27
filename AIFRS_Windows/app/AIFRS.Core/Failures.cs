namespace AIFRS.Core;

/// <summary>What is said, and logged, when something fails.</summary>
public static class Failures
{
    public static string Describe(Exception error) => error is ApiException
        ? error.Message
        : $"Something went wrong: {error.Message} Your past analyses are safe.";

    /// <summary>What a person can do about a run that stopped.</summary>
    public static string NextStep(string message)
    {
        bool Says(string words) => message.Contains(words, StringComparison.OrdinalIgnoreCase);

        // The engine's own messages, and those of the data sources ("… failed: …").
        return Says("failed unexpectedly")
                ? "This is a fault in the app, not in your figures. Start it again; your past analyses are safe."
            : Says("took too long")
                ? "Start it again as it is. What it has already downloaded is kept, so it may be quicker."
            : Says("could not") || Says("failed") || Says("timed out") || Says("could be loaded") || Says("No candidate assets")
                ? "Check your internet connection, then try again. The figures come from NSE, Yahoo Finance and AMFI, and one of them may be unreachable just now."
                : "Change your goal or limits, then try again.";
    }

    /// <summary>The kind and place only: a message could carry something the person typed.</summary>
    public static string ForLog(Exception error) => $"Unexpected error: {error.GetType().Name}\n{error.StackTrace}";
}

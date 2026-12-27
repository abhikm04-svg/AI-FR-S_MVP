namespace AIFRS.Core;

/// <summary>What is said, and logged, when something fails.</summary>
public static class Failures
{
    public static string Describe(Exception error) => error is ApiException
        ? error.Message
        : $"Something went wrong: {error.Message} Your past analyses are safe.";

    /// <summary>The kind and place only: a message could carry something the person typed.</summary>
    public static string ForLog(Exception error) => $"Unexpected error: {error.GetType().Name}\n{error.StackTrace}";
}

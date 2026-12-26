namespace AIFRS.Core;

/// <summary>What the settings screen says about each provider.</summary>
public sealed record ProviderChoice(string Id, string Name, string? KeyPage, bool MayCharge, string Note)
{
    public static IReadOnlyList<ProviderChoice> All { get; } =
    [
        new("openrouter", "OpenRouter", "https://openrouter.ai/keys", true,
            "One sign-in for many models. Use is billed to your OpenRouter credit."),
        new("gemini", "Gemini", "https://aistudio.google.com/apikey", true, "Google's models, with your own API key."),
        new("claude", "Claude", "https://platform.claude.com/settings/keys", true, "Anthropic's models, with your own API key."),
        new("openai", "OpenAI", "https://platform.openai.com/api-keys", true, "OpenAI's models, with your own API key."),
        new("custom", "Any other (OpenAI-compatible)", null, true,
            "Any service with an OpenAI-style address, including one running on this PC."),
    ];

    public const string Automatic = "Automatic (recommended)";

    /// <summary>Shown, and to be accepted, before a paid provider is connected.</summary>
    public static string ChargeWarning(string name) =>
        $"{name} may charge you for every report it writes. AIFRS charges nothing and never pays for you. Set a spending limit with {name} if you want one.";

    public const string WhatIsSent =
        "To write a report, the figures of that analysis (your goal, amounts, limits and the instruments it screened) are sent to the provider you choose. Nothing else leaves your PC for it.";
}

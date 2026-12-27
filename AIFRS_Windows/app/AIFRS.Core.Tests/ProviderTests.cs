namespace AIFRS.Core.Tests;

public class ProviderTests
{
    private static ProviderInfo Info(bool ready, bool temporary = false) =>
        new("gemini", "Gemini", "", "https://example.test", ready, ready, temporary);

    [Theory]
    [InlineData(null, false, "Reports are written without AI.")]
    [InlineData("gemini", true, "Reports are written with Gemini.")]
    [InlineData("gemini", false, "Gemini is chosen but not set up, so reports are written without AI.")]
    public void TheStatusSaysWhoReallyWrites(string? chosen, bool ready, string expected) =>
        Assert.Equal(expected, ProviderChoice.Status(new SettingsInfo(chosen, [Info(ready)])));

    [Theory]
    [InlineData(true, true, false, "encrypted")]
    [InlineData(true, true, true, "until AIFRS closes")]
    [InlineData(false, true, false, "Saved.")]
    [InlineData(false, false, false, "not set up")]
    public void SavingSaysWhatHappenedToTheKey(bool entered, bool ready, bool temporary, string expected)
    {
        var said = ProviderChoice.Saved(entered, Info(ready, temporary));
        Assert.Contains(expected, said);
        Assert.Equal(entered && ready && !temporary, said.Contains("encrypted"));
    }
}

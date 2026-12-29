namespace AIFRS.Core;

/// <summary>A fund whose holdings are unknown, and where to get its file.</summary>
public sealed record UnknownFund(string Fund, FundHouse House, Uri? Link);

/// <summary>The words and choices around the files a person opens themselves.</summary>
public static class FundFiles
{
    public const string Explanation =
        "Every month each fund house publishes a list of what its funds own. These lists are public and hold nothing about you. "
        + "To fill in a fund the app does not download, open the house's page, save its latest monthly portfolio (.xlsx) "
        + "and open that file here. Once a month is enough.";

    public const string LinkRule = "A link opens in your own browser, only when you click it.";

    /// <summary>The houses to show for what was typed, under the heading each belongs to.</summary>
    public static IReadOnlyList<(string Heading, IReadOnlyList<FundHouse> Houses)> Grouped(
        IReadOnlyList<FundHouse> houses, string words)
    {
        var shown = houses.Where(h => h.Name.Contains(words.Trim(), StringComparison.OrdinalIgnoreCase)).ToList();
        return new (string Heading, IReadOnlyList<FundHouse> Houses)[]
        {
            ("Houses of your funds", shown.Where(h => h.Held).ToList()),
            ("Fund houses' pages", shown.Where(h => !h.Held && h.Known).ToList()),
            ("Page not known", shown.Where(h => !h.Held && !h.Known).ToList()),
        }.Where(g => g.Houses.Count > 0).ToList();
    }

    /// <summary>A link only for an https address.</summary>
    public static Uri? Link(string url) =>
        Uri.TryCreate(url, UriKind.Absolute, out var link) && link.Scheme == Uri.UriSchemeHttps ? link : null;

    /// <summary>For a fund whose house is not listed. AMFI's terms allow a link to its home page only.</summary>
    public static readonly FundHouse Unlisted = new(
        "house not listed",
        "https://www.amfiindia.com/",
        "This house's page is not known. Open AMFI's home page and look for Portfolio Disclosure.");

    /// <summary>The funds of an overlap that a downloaded file could fill in.</summary>
    public static IReadOnlyList<UnknownFund> Unknown(Overlap overlap, FundHouses list) =>
        [.. overlap.Funds
            .Where(f => f.UnknownBecause is not null && !f.NoFile)
            .Select(f =>
            {
                var house = list.Houses.FirstOrDefault(h => h.Name == f.House) ?? Unlisted;
                return new UnknownFund(f.Name, house, Link(house.Url));
            })];

    /// <summary>Whether the file has anything to take.</summary>
    public static bool Usable(OpenedFile file) => file.Read.Exists(s => !file.KeptNewer.Contains(s.Name));

    /// <summary>A file that filled in none of the funds asked for is not a success.</summary>
    public static bool FilledNothing(OpenedFile file) => file.Filled.Count == 0 && file.Missing.Count + file.Unusable.Count > 0;

    /// <summary>What a file holds, or what came of using it.</summary>
    public static string Summary(OpenedFile file)
    {
        var parts = new List<string>();
        var verb = file.Used ? "Read from your file" : "Found in your file";
        var taken = file.Read.Where(s => !file.KeptNewer.Contains(s.Name)).Select(s => $"{s.Name} (as on {Format.Day(s.AsOf ?? "")}, {s.Securities} holdings)").ToList();
        if (taken.Count > 0)
        {
            parts.Add($"{verb}: {string.Join(", ", taken)}.");
        }

        if (file.KeptNewer.Count > 0)
        {
            parts.Add($"A newer file is already held for: {string.Join(", ", file.KeptNewer)}.");
        }

        if (file.Refused.Count > 0)
        {
            parts.Add($"Left out: {string.Join("; ", file.Refused)}.");
        }

        if (file.Filled.Count > 0)
        {
            parts.Add($"{(file.Used ? "Filled in" : "It would fill in")}: {string.Join(", ", file.Filled)}.");
        }

        if (file.Unusable.Count > 0)
        {
            parts.Add($"In the file but with too few shares to compare, so still unknown: {string.Join(", ", file.Unusable)}.");
        }

        if (file.Missing.Count > 0)
        {
            parts.Add($"Not in this file, or named differently in it: {string.Join(", ", file.Missing)}.");
        }

        return string.Join(" ", parts);
    }
}

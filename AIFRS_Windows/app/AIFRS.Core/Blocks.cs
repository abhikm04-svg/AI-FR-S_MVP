namespace AIFRS.Core;

/// <summary>What a results screen is made of. The window only draws these.</summary>
public abstract record Block;

public sealed record Title(string Text) : Block;

public sealed record Section(string Text, string? Subtitle = null) : Block;

public sealed record Subheading(string Text) : Block;

public sealed record Note(string Text) : Block;

public sealed record Warning(string Text) : Block;

public sealed record Bullets(IReadOnlyList<string> Items) : Block;

/// <summary>A list kept closed until asked for.</summary>
public sealed record Fold(string Title, IReadOnlyList<string> Items) : Block;

/// <param name="Help">What a column means, by its heading.</param>
public sealed record Table(
    IReadOnlyList<string> Headers, IReadOnlyList<IReadOnlyList<string>> Rows,
    IReadOnlyDictionary<string, string>? Help = null) : Block;

public sealed record Facts(IReadOnlyList<(string Label, string Value)> Items) : Block;

public sealed record Cards(IReadOnlyList<(string Title, string Big, string Small)> Items) : Block;

/// <param name="Detail">What kind of holding it is, under its name.</param>
public sealed record SuggestedHolding(string Name, string Detail, double Percent, string? Amount, string? Monthly);

/// <summary>One asset class of the portfolio, with what its holdings add up to.</summary>
public sealed record SuggestedClass(
    string Name, double Percent, string? Amount, string? Monthly, IReadOnlyList<SuggestedHolding> Holdings);

/// <summary>The suggested portfolio, class by class. Amounts only where money was given.</summary>
public sealed record SuggestedTable(IReadOnlyList<SuggestedClass> Classes, string? Amount, string? Monthly) : Block;

public sealed record Allocation(IReadOnlyList<(string Class, double Percent)> Parts) : Block;

/// <param name="Dotted">A series whose every point is marked, so that even one shows.</param>
public sealed record LineChart(
    string Description, IReadOnlyList<(string Name, IReadOnlyList<PricePoint> Points)> Series,
    string? Dotted = null, bool Rupees = false) : Block;

/// <summary>Where the price chart goes. It is filled in once the prices have arrived.</summary>
public sealed record PriceSection(IReadOnlyList<Block> Blocks) : Block;

/// <summary>Where the app offers to open a file for the funds with unknown holdings.</summary>
public sealed record HoldingsFiles(Overlap Overlap) : Block;

public sealed record ScatterChart(IReadOnlyList<AssetMetrics> Assets) : Block;

public sealed record Report(IReadOnlyList<MarkdownLine> Lines) : Block;

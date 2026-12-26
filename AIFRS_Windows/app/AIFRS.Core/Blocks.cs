namespace AIFRS.Core;

/// <summary>What a results screen is made of. The window only draws these.</summary>
public abstract record Block;

public sealed record Title(string Text) : Block;

public sealed record Section(string Text, string? Subtitle = null) : Block;

public sealed record Subheading(string Text) : Block;

public sealed record Note(string Text) : Block;

public sealed record Warning(string Text) : Block;

public sealed record Bullets(IReadOnlyList<string> Items) : Block;

public sealed record Table(IReadOnlyList<string> Headers, IReadOnlyList<IReadOnlyList<string>> Rows) : Block;

public sealed record Facts(IReadOnlyList<(string Label, string Value)> Items) : Block;

public sealed record Cards(IReadOnlyList<(string Title, string Big, string Small)> Items) : Block;

public sealed record Allocation(IReadOnlyList<(string Class, double Percent)> Parts) : Block;

public sealed record LineChart(string Description, IReadOnlyList<(string Name, IReadOnlyList<PricePoint> Points)> Series) : Block;

public sealed record ScatterChart(IReadOnlyList<AssetMetrics> Assets) : Block;

public sealed record Report(IReadOnlyList<MarkdownLine> Lines) : Block;

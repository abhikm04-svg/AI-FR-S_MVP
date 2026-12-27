namespace AIFRS.Core;

public enum LineKind
{
    Paragraph,
    Heading,
    Bullet,
    Quote,
    Rule,
}

public sealed record Span(string Text, bool Bold);

public sealed record MarkdownLine(LineKind Kind, IReadOnlyList<Span> Spans)
{
    public string Text => string.Concat(Spans.Select(s => s.Text));
}

/// <summary>The little Markdown the reports use. Anything else is shown as written.</summary>
public static class Markdown
{
    public static IReadOnlyList<MarkdownLine> Parse(string text)
    {
        var lines = new List<MarkdownLine>();
        foreach (var raw in text.ReplaceLineEndings("\n").Split('\n'))
        {
            var line = raw.Trim();
            if (line.Length == 0)
            {
                continue;
            }

            if (line is "---" or "***" or "___")
            {
                lines.Add(new(LineKind.Rule, []));
                continue;
            }

            var (kind, rest) = line switch
            {
                ['#', ..] => (LineKind.Heading, line.TrimStart('#').Trim()),
                ['-' or '*' or '•', ' ', ..] => (LineKind.Bullet, line[2..].Trim()),
                ['>', ..] => (LineKind.Quote, line[1..].Trim()),
                _ => (LineKind.Paragraph, line),
            };
            lines.Add(new(kind, Spans(rest)));
        }

        return lines;
    }

    private static List<Span> Spans(string text)
    {
        var parts = text.Split("**");
        // An unmatched marker is ordinary text.
        if (parts.Length % 2 == 0)
        {
            return [new(text, false)];
        }

        return [.. parts.Select((p, i) => new Span(p, i % 2 == 1)).Where(s => s.Text.Length > 0)];
    }
}

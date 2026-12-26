using System.Text;
using System.Text.RegularExpressions;

namespace AIFRS.Core;

/// <summary>Looks for keys and secrets in files. Used to check that what we install carries none.</summary>
public static partial class CredentialScanner
{
    private static readonly string[] ForbiddenExtensions = [".env", ".pem", ".pfx", ".p12", ".key", ".db", ".sqlite"];

    [GeneratedRegex(
        @"sk-(?:ant-|proj-|svcacct-|or-v1-)[A-Za-z0-9_\-]{24,}"
        + @"|(?<![A-Za-z0-9_\-])sk-[A-Za-z0-9]{32,}"
        + @"|AIza[A-Za-z0-9_\-]{35}"
        + @"|AKIA[A-Z0-9]{16}"
        + @"|gh[pousr]_[A-Za-z0-9]{36}"
        + @"|-----BEGIN (?:[A-Z]+ )?PRIVATE KEY-----\r?\n[A-Za-z0-9+/]{32}"
        + @"|postgres(?:ql)?://[^\s:/@]+:[^\s@/]+@")]
    private static partial Regex Secret();

    /// <summary>Names of the files that look like they hold a secret, with why.</summary>
    public static IReadOnlyList<string> Scan(string folder)
    {
        var findings = new List<string>();
        foreach (var path in Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories))
        {
            var name = Path.GetRelativePath(folder, path);
            if (ForbiddenExtensions.Contains(Path.GetExtension(path), StringComparer.OrdinalIgnoreCase))
            {
                findings.Add($"{name}: a file of this kind must not be shipped");
                continue;
            }

            var bytes = File.ReadAllBytes(path);
            // Secrets may be stored as one byte or two bytes (UTF-16, as .NET stores strings) per letter.
            string[] readings =
            [
                Encoding.Latin1.GetString(bytes),
                Encoding.Unicode.GetString(bytes),
                Encoding.Unicode.GetString(bytes, Math.Min(1, bytes.Length), Math.Max(bytes.Length - 1, 0)),
            ];
            if (readings.Any(text => Secret().IsMatch(text)))
            {
                findings.Add($"{name}: contains something that looks like a key");
            }
        }

        return findings;
    }
}

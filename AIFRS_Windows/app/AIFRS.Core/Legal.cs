using System.Reflection;
using System.Security.Cryptography;
using System.Text;

namespace AIFRS.Core;

/// <summary>The disclaimer, its short form, and whether it has been acknowledged.</summary>
public static class Legal
{
    public static string Disclaimer { get; } = Read("DISCLAIMER.txt");

    /// <summary>The same statements, for a report that no AI wrote.</summary>
    public static string DisclaimerWithoutAi { get; } = Read("DISCLAIMER_NO_AI.txt");

    /// <summary>The wording for a report, by what wrote its commentary.</summary>
    public static string For(string reportSource) => reportSource.Length > 0 ? Disclaimer : DisclaimerWithoutAi;

    public static string ShortNotice { get; } = Read("SHORT_NOTICE.txt");

    /// <summary>A copied or saved report: the disclaimer is added if the text does not end with it.</summary>
    public static string WithDisclaimer(string report, string? disclaimer = null)
    {
        var body = report.TrimEnd();
        return body.EndsWith(Disclaimer, StringComparison.Ordinal) || body.EndsWith(DisclaimerWithoutAi, StringComparison.Ordinal)
            ? body + "\n"
            : $"{body}\n\n---\n\n# **Disclaimer**\n{disclaimer ?? Disclaimer}\n";
    }

    private static string Read(string name)
    {
        using var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(name)!;
        using var reader = new StreamReader(stream);
        return reader.ReadToEnd().ReplaceLineEndings("\n").Trim();
    }
}

/// <summary>Remembers which text was acknowledged, so a changed text is shown again.</summary>
public sealed class Acknowledgement(string dataFolder, string? text = null)
{
    private readonly string _file = Path.Combine(dataFolder, "acknowledged.txt");
    private readonly string _digest = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(text ?? Legal.Disclaimer)));

    public bool IsGiven => File.Exists(_file) && File.ReadAllText(_file).Trim() == _digest;

    public void Give()
    {
        Directory.CreateDirectory(dataFolder);
        File.WriteAllText(_file, _digest);
    }
}

/// <summary>The folder for this user's data, and the id their history is kept under.</summary>
public static class AppData
{
    /// <summary><c>AIFRS_DATA_DIR</c>, else the per-user application data folder. The backend
    /// uses the same rule.</summary>
    public static string Folder()
    {
        var set = Environment.GetEnvironmentVariable("AIFRS_DATA_DIR");
        return string.IsNullOrEmpty(set)
            ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "AIFRS")
            : set;
    }

    public static string UserId(string folder)
    {
        var file = Path.Combine(folder, "user-id.txt");
        if (File.Exists(file))
        {
            var stored = File.ReadAllText(file).Trim();
            if (Guid.TryParse(stored, out _))
            {
                return stored;
            }
        }

        var id = Guid.NewGuid().ToString();
        Directory.CreateDirectory(folder);
        File.WriteAllText(file, id);
        return id;
    }
}

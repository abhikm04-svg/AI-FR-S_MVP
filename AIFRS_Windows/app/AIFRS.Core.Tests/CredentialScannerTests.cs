using System.Text;

namespace AIFRS.Core.Tests;

public sealed class CredentialScannerTests : IDisposable
{
    private readonly string _folder = Directory.CreateTempSubdirectory("aifrs-scan").FullName;

    public void Dispose() => Directory.Delete(_folder, recursive: true);

    private void Write(string name, byte[] content) => File.WriteAllBytes(Path.Combine(_folder, name), content);

    // Built at run time, so that no scanner takes this source file for a leak.
    public static TheoryData<string> Secrets => new()
    {
        "sk-ant-" + new string('a', 40),
        "sk-proj-" + new string('b', 40),
        "sk-or-v1-" + new string('c', 40),
        "key=sk-" + new string('d', 48),
        "AIza" + new string('e', 35),
        "AKIA" + new string('F', 16),
        "ghp_" + new string('g', 36),
        "-----BEGIN " + "PRIVATE KEY-----\n" + new string('h', 64),
        "postgresql://someone:" + "hunter2@db.example/app",
    };

    [Theory]
    [MemberData(nameof(Secrets))]
    public void FindsAKeyInEitherEncoding(string secret)
    {
        Write("narrow.dll", Encoding.UTF8.GetBytes("xx " + secret + " yy"));
        Write("wide.dll", Encoding.Unicode.GetBytes("xx " + secret + " yy"));
        Write("shifted.dll", [0, .. Encoding.Unicode.GetBytes(secret)]);

        Assert.Equal(3, CredentialScanner.Scan(_folder).Count);
    }

    [Fact]
    public void RefusesSecretFilesByName()
    {
        Write("settings.env", []);
        Write("cache.db", []);

        Assert.Equal(2, CredentialScanner.Scan(_folder).Count);
    }

    [Fact]
    public void PassesOrdinaryFiles()
    {
        Write("readme.txt", Encoding.UTF8.GetBytes("Enter your sk-... key, or -----BEGIN PRIVATE KEY----- labels."));
        Write("empty.bin", []);
        Write("one.bin", [1]);

        Assert.Empty(CredentialScanner.Scan(_folder));
    }
}

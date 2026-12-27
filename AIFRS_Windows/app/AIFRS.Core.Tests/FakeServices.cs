using System.Diagnostics;

namespace AIFRS.TestSupport;

/// <summary>The stand-in for every outside service (backend/examples/fakes.rs).</summary>
public sealed class FakeServices : IDisposable
{
    private readonly Process _process;

    public FakeServices(string path)
    {
        _process = Process.Start(new ProcessStartInfo(path)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
        })!;
        const string prefix = "AIFRS_FAKES ";
        var line = _process.StandardOutput.ReadLine();
        Address = line is not null && line.StartsWith(prefix, StringComparison.Ordinal)
            ? line[prefix.Length..]
            : throw new InvalidOperationException("The fake services did not start: cargo build --examples");
    }

    public string Address { get; }

    public void Dispose()
    {
        _process.StandardInput.Close();
        if (!_process.WaitForExit(5000))
        {
            _process.Kill();
        }

        _process.Dispose();
    }
}

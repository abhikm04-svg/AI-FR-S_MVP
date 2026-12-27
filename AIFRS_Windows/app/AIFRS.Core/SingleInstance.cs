using System.Security.Cryptography;
using System.Text;

namespace AIFRS.Core;

/// <summary>One AIFRS at a time for each data folder.</summary>
public static class SingleInstance
{
    /// <summary>Held while the app runs; setup and uninstall (installer/aifrs.iss) ask for it to be
    /// closed first.</summary>
    public const string RunningName = "AIFRS-running";

    /// <summary>Holds the folder until disposed, or returns null if another instance has it.</summary>
    public static IDisposable? TryClaim(string folder)
    {
        var path = Path.GetFullPath(folder).ToUpperInvariant();
        var name = "Local\\AIFRS-" + Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(path)))[..32];
        // Only its existence matters, so it is never acquired and any thread may close it.
        var mutex = new Mutex(initiallyOwned: false, name, out var created);
        if (created)
        {
            return mutex;
        }

        mutex.Dispose();
        return null;
    }
}

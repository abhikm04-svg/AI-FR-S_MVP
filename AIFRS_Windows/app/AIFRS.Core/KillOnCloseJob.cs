using System.Diagnostics;
using System.Diagnostics.CodeAnalysis;
using System.Runtime.InteropServices;
using System.Runtime.Versioning;

namespace AIFRS.Core;

/// <summary>
/// A Windows job object that kills its processes when the last handle closes: the backstop that stops
/// the backend even if the app is killed. Does nothing on other systems.
/// </summary>
[ExcludeFromCodeCoverage(Justification = "Windows only; the installed-app test kills the app and checks the backend.")]
public sealed partial class KillOnCloseJob : IDisposable
{
    private const int ExtendedLimitInformation = 9;
    private const uint KillOnJobClose = 0x2000;

    private nint _handle;

    private KillOnCloseJob(nint handle) => _handle = handle;

    public static KillOnCloseJob? TryAssign(Process process) =>
        OperatingSystem.IsWindows() ? Assign(process) : null;

    [SupportedOSPlatform("windows")]
    private static KillOnCloseJob? Assign(Process process)
    {
        var handle = CreateJobObject(0, null);
        if (handle == 0)
        {
            return null;
        }

        var job = new KillOnCloseJob(handle);
        var limits = new ExtendedLimits { Basic = { LimitFlags = KillOnJobClose } };
        if (SetInformationJobObject(handle, ExtendedLimitInformation, ref limits, Marshal.SizeOf<ExtendedLimits>())
            && AssignProcessToJobObject(handle, process.Handle))
        {
            return job;
        }

        job.Dispose();
        return null;
    }

    public void Dispose()
    {
        if (_handle != 0 && OperatingSystem.IsWindows())
        {
            CloseHandle(_handle);
            _handle = 0;
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BasicLimits
    {
        public long PerProcessUserTimeLimit;
        public long PerJobUserTimeLimit;
        public uint LimitFlags;
        public nuint MinimumWorkingSetSize;
        public nuint MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public nuint Affinity;
        public uint PriorityClass;
        public uint SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ExtendedLimits
    {
        public BasicLimits Basic;
        public ulong ReadOperationCount;
        public ulong WriteOperationCount;
        public ulong OtherOperationCount;
        public ulong ReadTransferCount;
        public ulong WriteTransferCount;
        public ulong OtherTransferCount;
        public nuint ProcessMemoryLimit;
        public nuint JobMemoryLimit;
        public nuint PeakProcessMemoryUsed;
        public nuint PeakJobMemoryUsed;
    }

    [DllImport("kernel32.dll", EntryPoint = "CreateJobObjectW", CharSet = CharSet.Unicode)]
    private static extern nint CreateJobObject(nint security, string? name);

    [DllImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetInformationJobObject(nint job, int infoClass, ref ExtendedLimits info, int length);

    [DllImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AssignProcessToJobObject(nint job, nint process);

    [DllImport("kernel32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool CloseHandle(nint handle);
}

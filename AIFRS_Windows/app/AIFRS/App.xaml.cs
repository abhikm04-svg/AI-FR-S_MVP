using System.Diagnostics;
using System.Runtime.InteropServices;
using AIFRS.Core;
using Microsoft.UI.Xaml;

namespace AIFRS;

public partial class App : Application
{
    private const int Restore = 9;
    private IDisposable? _claim;
    private Mutex? _running;
    private Window? _window;

    public App()
    {
        InitializeComponent();
        // The last resort: an error is shown and the app, with any run under way, stays.
        UnhandledException += (_, args) =>
        {
            if (_window is MainWindow window)
            {
                args.Handled = true;
                window.Report(args.Exception);
            }
        };
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        _claim = SingleInstance.TryClaim(AppData.Folder());
        if (_claim is null)
        {
            // Already open: bring that window forward instead of starting a second backend.
            BringForward();
            Environment.Exit(0);
        }

        _running = new Mutex(initiallyOwned: false, SingleInstance.RunningName);
        _window = new MainWindow();
        _window.Activate();
    }

    private static void BringForward()
    {
        foreach (var other in Process.GetProcessesByName("AIFRS"))
        {
            using (other)
            {
                if (other.Id != Environment.ProcessId && other.MainWindowHandle != IntPtr.Zero)
                {
                    // Restoring a window that is not minimised would un-maximise it.
                    if (IsIconic(other.MainWindowHandle))
                    {
                        ShowWindow(other.MainWindowHandle, Restore);
                    }

                    SetForegroundWindow(other.MainWindowHandle);
                }
            }
        }
    }

    [DllImport("user32.dll")]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ShowWindow(IntPtr window, int command);

    [DllImport("user32.dll")]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool IsIconic(IntPtr window);

    [DllImport("user32.dll")]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(IntPtr window);
}

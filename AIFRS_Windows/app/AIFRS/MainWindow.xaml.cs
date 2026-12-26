using AIFRS.Core;
using Microsoft.UI.Xaml;

namespace AIFRS;

public sealed partial class MainWindow : Window
{
    private BackendProcess? _backend;
    private bool _closed;

    public MainWindow()
    {
        InitializeComponent();
        Title = "AIFRS";
        Closed += OnClosed;
        _ = StartBackendAsync();
    }

    private async Task StartBackendAsync()
    {
        try
        {
            var backend = await BackendProcess.StartAsync(Path.Combine(AppContext.BaseDirectory, "aifrs-backend.exe"));
            if (_closed)
            {
                await backend.DisposeAsync();
                return;
            }

            _backend = backend;
            using var response = await backend.Client.GetAsync("health");
            response.EnsureSuccessStatusCode();
            BackendStatus.Text = "The analysis engine is running.";
        }
        catch (Exception error) when (error is BackendStartException or HttpRequestException)
        {
            BackendStatus.Text = error.Message;
        }
    }

    private void OnClosed(object sender, WindowEventArgs args)
    {
        _closed = true;
        if (_backend is { } backend)
        {
            _backend = null;
            // Off the UI thread, which is waiting here and could not run a continuation.
            Task.Run(async () => await backend.DisposeAsync()).GetAwaiter().GetResult();
        }
    }
}

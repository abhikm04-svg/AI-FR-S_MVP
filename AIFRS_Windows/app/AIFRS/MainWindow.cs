using AIFRS.Core;
using AIFRS.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS;

public sealed partial class MainWindow : Window, IShell
{
    private readonly Grid _root = new();
    private readonly Grid _body = new();
    private readonly ContentControl _page = new()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
        VerticalContentAlignment = VerticalAlignment.Stretch,
        IsTabStop = false,
    };
    private readonly InfoBar _message = new InfoBar { IsOpen = false }.Id("Message");
    private readonly TextBlock _status = Ui.Muted("Starting the analysis engine…").Id("BackendStatus");
    private readonly Acknowledgement _acknowledgement = new(AppData.Folder());

    private BackendProcess? _backend;
    private ApiClient? _api;
    private bool _closed;

    public MainWindow()
    {
        Title = "AIFRS";
        _root.RowDefinitions.Add(new RowDefinition());
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _root.Children.Add(_body);

        // Under every screen, whatever it shows.
        var footer = Ui.Column(2, Ui.Text(Legal.ShortNotice).Id("ShortNotice"), _status);
        footer.Padding = new Thickness(16, 8, 16, 10);
        Grid.SetRow(footer, 1);
        _root.Children.Add(footer);
        Content = _root;

        Closed += OnClosed;
        if (_acknowledgement.IsGiven)
        {
            ShowApp();
        }
        else
        {
            ShowFirstRun();
        }

        _ = StartBackendAsync();
    }

    public ApiClient Api => _api ?? throw new ApiException("The analysis engine is still starting. Try again in a moment.");

    public Window Window => this;

    public XamlRoot Root => _root.XamlRoot;

    public void Go(UIElement page)
    {
        _message.IsOpen = false;
        _page.Content = page;
    }

    public void Say(string message, InfoBarSeverity severity)
    {
        _message.Severity = severity;
        _message.Message = message;
        _message.IsOpen = true;
    }

    private void ShowFirstRun()
    {
        var accept = Ui.Button("I have read and understood this", "Acknowledge", () =>
        {
            _acknowledgement.Give();
            ShowApp();
        }, accent: true);
        _body.Children.Clear();
        _body.Children.Add(Ui.Page(Ui.Column(
            16,
            Ui.Heading("Before you use AIFRS", 28),
            Ui.Card(Ui.Text(Legal.Disclaimer).Id("FirstRunDisclaimer")),
            accept)));
    }

    private void ShowApp()
    {
        var navigation = new NavigationView
        {
            IsSettingsVisible = false,
            IsBackButtonVisible = NavigationViewBackButtonVisible.Collapsed,
            PaneDisplayMode = NavigationViewPaneDisplayMode.Left,
            OpenPaneLength = 200,
        };
        foreach (var (tag, label) in new[] { ("profile", "New analysis"), ("history", "History"), ("settings", "Settings"), ("about", "About") })
        {
            navigation.MenuItems.Add(new NavigationViewItem { Content = label, Tag = tag }.Id("Nav-" + tag));
        }

        var content = new Grid();
        content.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        content.RowDefinitions.Add(new RowDefinition());
        content.Children.Add(_message);
        Grid.SetRow(_page, 1);
        content.Children.Add(_page);
        navigation.Content = content;
        navigation.ItemInvoked += (_, args) =>
        {
            if (args.InvokedItemContainer?.Tag is string tag)
            {
                Open(tag);
            }
        };
        navigation.SelectedItem = navigation.MenuItems[0];

        _body.Children.Clear();
        _body.Children.Add(navigation);
        Open("profile");
    }

    private void Open(string tag) => Go(tag switch
    {
        "history" => new HistoryPage(this),
        "settings" => new SettingsPage(this),
        "about" => new AboutPage(),
        _ => new ProfilePage(this),
    });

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
            _api = new ApiClient(backend.Client, AppData.UserId(AppData.Folder()));
            _status.Text = "The analysis engine is running.";
        }
        catch (Exception error) when (error is BackendStartException or HttpRequestException)
        {
            _status.Text = error.Message;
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

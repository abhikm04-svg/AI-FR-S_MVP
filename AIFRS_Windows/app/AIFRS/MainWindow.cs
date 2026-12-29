using AIFRS.Core;
using AIFRS.Pages;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Media.Imaging;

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

    private BackendSupervisor? _engine;
    private bool _reminded;
    private ApiClient? _api;
    private NavigationView? _menu;

    public MainWindow()
    {
        Title = "AIFRS";
        Fit();
        _page.ContentTransitions = [new EntranceThemeTransition()];
        Theme.Use(Application.Current.RequestedTheme == ApplicationTheme.Dark);
        _root.ActualThemeChanged += (root, _) => Theme.Use(root.ActualTheme == ElementTheme.Dark);
        // Mica behind the title bar and the menu, where this Windows has it.
        if (MicaController.IsSupported())
        {
            SystemBackdrop = new MicaBackdrop();
        }
        else
        {
            _root.Background = Theme.Page;
        }

        var icon = Path.Combine(AppContext.BaseDirectory, "aifrs.ico");
        AppWindow.SetIcon(icon);
        var name = Ui.Muted("AIFRS");
        name.VerticalAlignment = VerticalAlignment.Center;
        var titleBar = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Height = 32, Padding = new Thickness(16, 0, 0, 0) };
        titleBar.Children.Add(new Image { Width = 16, Height = 16, Source = new BitmapImage(new Uri(icon)) });
        titleBar.Children.Add(name);
        ExtendsContentIntoTitleBar = true;
        AppWindow.TitleBar.PreferredTheme = TitleBarTheme.UseDefaultAppMode;
        SetTitleBar(titleBar);

        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _root.RowDefinitions.Add(new RowDefinition());
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        _root.Children.Add(titleBar);
        Grid.SetRow(_message, 1);
        _root.Children.Add(_message);
        Grid.SetRow(_body, 2);
        _root.Children.Add(_body);

        // Under every screen, whatever it shows.
        var footer = Ui.Column(2, Ui.Text(Legal.ShortNotice).Id("ShortNotice"), _status);
        footer.Padding = new Thickness(16, 8, 16, 10);
        Grid.SetRow(footer, 3);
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

    /// <summary>A first size that shows the results without scrolling where the screen allows, and a
    /// least size below which the screens are not laid out.</summary>
    private void Fit()
    {
        var scale = GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)) / 96.0;
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        var width = Math.Min((int)(1280 * scale), area.Width);
        var height = Math.Min((int)(880 * scale), area.Height);
        AppWindow.MoveAndResize(new Windows.Graphics.RectInt32(
            area.X + ((area.Width - width) / 2), area.Y + ((area.Height - height) / 2), width, height));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = Math.Min((int)(800 * scale), area.Width);
            presenter.PreferredMinimumHeight = Math.Min((int)(560 * scale), area.Height);
        }
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")]
    [System.Runtime.InteropServices.DefaultDllImportSearchPaths(System.Runtime.InteropServices.DllImportSearchPath.System32)]
    private static extern uint GetDpiForWindow(IntPtr window);

    public ApiClient Api => _api ?? throw new ApiException($"The analysis engine is not ready. {_status.Text}");

    public string? EngineGone { get; private set; }

    public Window Window => this;

    public XamlRoot Root => _root.XamlRoot;

    public void Go(UIElement page)
    {
        _message.IsOpen = false;
        _page.Content = page;
        // A plan can be opened from a report; the menu then says where the person is.
        if (page is PlanPage && _menu is { } menu)
        {
            menu.SelectedItem = menu.MenuItems.OfType<NavigationViewItem>().First(i => (string)i.Tag == "plans");
        }
    }

    public void Say(string message, InfoBarSeverity severity)
    {
        _message.Severity = severity;
        _message.Message = message;
        _message.IsOpen = true;
    }

    public void Report(Exception error)
    {
        new EngineLog(Path.Combine(AppData.Folder(), "engine.log")).Write(Failures.ForLog(error));
        Say(Failures.Describe(error), InfoBarSeverity.Error);
    }

    private void ShowFirstRun()
    {
        var accept = Ui.Button("I have read and understood this", "Acknowledge", () => this.Do(() =>
        {
            _acknowledgement.Give();
            ShowApp();
            return Task.CompletedTask;
        }), accent: true);
        _body.Children.Clear();
        _body.Children.Add(Ui.Page(Ui.Column(
            16,
            Ui.Heading("Before you use AIFRS", 28),
            Ui.Text("AIFRS looks at Indian shares, funds and ETFs for a goal you describe, and shows an illustrative portfolio and how it would have done. It works it all out on this PC.").Prose(),
            // The same words, one sentence to a paragraph so that each is read.
            Ui.Card(Ui.Text(Legal.Disclaimer.Replace(". ", ".\n\n", StringComparison.Ordinal)).Id("FirstRunDisclaimer").Prose()),
            accept)));
    }

    private void ShowApp()
    {
        var navigation = new NavigationView
        {
            IsSettingsVisible = false,
            IsBackButtonVisible = NavigationViewBackButtonVisible.Collapsed,
            // Full beside a wide page, icons beside a narrow one, and never hidden altogether.
            PaneDisplayMode = NavigationViewPaneDisplayMode.Auto,
            CompactModeThresholdWidth = 0,
            ExpandedModeThresholdWidth = 900,
            OpenPaneLength = 200,
        };
        foreach (var (tag, label, icon) in new[]
        {
            ("profile", "New analysis", Symbol.Add), ("history", "History", Symbol.Clock), ("plans", "Plans", Symbol.Flag),
            ("portfolio", "Portfolio", Symbol.Library), ("fundfiles", "Fund files", Symbol.OpenFile),
            ("settings", "Settings", Symbol.Setting), ("about", "About", Symbol.Help),
        })
        {
            var item = new NavigationViewItem { Content = label, Tag = tag, Icon = new SymbolIcon(icon) }.Id("Nav-" + tag);
            ToolTipService.SetToolTip(item, label);
            navigation.MenuItems.Add(item);
        }

        var content = new Grid();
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
        _menu = navigation;

        _body.Children.Clear();
        _body.Children.Add(navigation);
        Open("profile");
    }

    private void Open(string tag) => Go(tag switch
    {
        "history" => new HistoryPage(this),
        "plans" => new PlansPage(this),
        "portfolio" => new PortfolioPage(this),
        "fundfiles" => new FundFilesPage(this),
        "settings" => new SettingsPage(this),
        "about" => new AboutPage(),
        _ => new ProfilePage(this),
    });

    private Task StartBackendAsync()
    {
        var folder = AppData.Folder();
        var log = new EngineLog(Path.Combine(folder, "engine.log"));
        _engine = new BackendSupervisor(
            () => BackendProcess.StartAsync(Path.Combine(AppContext.BaseDirectory, "aifrs-backend.exe"), log: log),
            (backend, status) =>
            {
                _api = backend is null ? null : new ApiClient(backend.Client, AppData.UserId(folder));
                _status.Text = status;
                // The bottom line speaks of the engine only while it starts or when something is wrong.
                _status.Visibility = backend is null ? Visibility.Visible : Visibility.Collapsed;
                EngineGone = backend is null && status != BackendSupervisor.Restarting ? status : null;
                log.Write(status);
                if (backend is not null && !_reminded && _acknowledgement.IsGiven)
                {
                    _reminded = true;
                    _ = Remind();
                }
            });
        return _engine.RunAsync();
    }

    /// <summary>On opening: says so when a plan's check-in is due.</summary>
    private async Task Remind()
    {
        try
        {
            if (Plans.Reminder(await Api.Plans()) is { } due)
            {
                Say(due, InfoBarSeverity.Informational);
            }
        }
        catch (ApiException)
        {
            // The status line already says what is wrong with the engine.
        }
    }

    private void OnClosed(object sender, WindowEventArgs args)
    {
        if (_engine is { } engine)
        {
            _engine = null;
            // Off the UI thread, which is waiting here and could not run a continuation.
            Task.Run(async () => await engine.DisposeAsync()).GetAwaiter().GetResult();
        }
    }
}

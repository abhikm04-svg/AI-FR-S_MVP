using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

internal sealed partial class SettingsPage : UserControl
{
    private readonly IShell _shell;
    private readonly StackPanel _column = Ui.Column(16);
    private string _shown = "";

    public SettingsPage(IShell shell)
    {
        _shell = shell;
        Content = Ui.Page(_column);
        Loaded += (_, _) => _shell.Do(async () => Show(await _shell.Api.Settings()));
    }

    private void Show(SettingsInfo settings)
    {
        if (_shown.Length == 0)
        {
            _shown = settings.Provider ?? "openrouter";
        }

        _column.Children.Clear();
        _column.Children.Add(Ui.Heading("Settings", 28));
        _column.Children.Add(Ui.Text(
            "AIFRS works without AI: every figure and a basic report are computed on this PC. Connect a provider if you want it to write the commentary."));
        _column.Children.Add(Ui.Muted(ProviderChoice.WhatIsSent));

        var current = ProviderChoice.All.FirstOrDefault(c => c.Id == settings.Provider);
        _column.Children.Add(Ui.Text(current is null ? "Reports are written without AI." : $"Reports are written with {current.Name}.").Id("ProviderStatus"));
        if (current is not null)
        {
            _column.Children.Add(Ui.Button("Stop using AI", "NoAi", () => _shell.Do(async () => Show(await _shell.Api.ChangeSettings("")))));
        }

        _column.Children.Add(Ui.Button("Sign in with OpenRouter", "OpenRouterSignIn", () => _shell.Do(SignIn), accent: true));

        var picker = new ComboBox { Header = "Or set up a provider with your own key", MinWidth = 320 }.Id("Provider");
        foreach (var choice in ProviderChoice.All)
        {
            picker.Items.Add(choice.Name);
        }

        picker.SelectedIndex = ProviderChoice.All.ToList().FindIndex(c => c.Id == _shown);
        picker.SelectionChanged += (_, _) =>
        {
            _shown = ProviderChoice.All[picker.SelectedIndex].Id;
            Show(settings);
        };
        _column.Children.Add(picker);
        _column.Children.Add(Ui.Card(Provider(
            ProviderChoice.All.First(c => c.Id == _shown),
            settings.Providers.First(p => p.Id == _shown))));
        _column.Children.Add(Ui.Card(FundData()));
    }

    private StackPanel Provider(ProviderChoice choice, ProviderInfo info)
    {
        var panel = Ui.Column(12, Ui.Text(choice.Note), Ui.Muted(ProviderChoice.ChargeWarning(choice.Name)).Id("ChargeWarning"));
        var address = new TextBox { Header = "Service address (https, or http on this PC)", Text = info.BaseUrl }.Id("BaseUrl");
        if (choice.Id == "custom")
        {
            panel.Children.Add(address);
        }

        if (choice.KeyPage is { } page)
        {
            panel.Children.Add(new HyperlinkButton { Content = $"1. Create a key at {choice.Name}", NavigateUri = new Uri(page) }.Id("KeyPage"));
        }

        var key = new PasswordBox
        {
            Header = info.HasKey ? "2. A key is saved. Paste another to replace it" : "2. Paste the key",
            PasswordRevealMode = PasswordRevealMode.Hidden,
        }.Id("ApiKey");
        panel.Children.Add(key);

        var model = new ComboBox { Header = "Model", IsEditable = true, MinWidth = 320 }.Id("Model");
        model.Items.Add(ProviderChoice.Automatic);
        var chosen = info.Model.Length > 0 ? info.Model : ProviderChoice.Automatic;
        if (chosen != ProviderChoice.Automatic)
        {
            model.Items.Add(chosen);
        }

        model.SelectedItem = chosen;
        var load = Ui.Button("List models", "ListModels", () => _shell.Do(async () =>
        {
            foreach (var name in await _shell.Api.Models(choice.Id))
            {
                if (!model.Items.Contains(name))
                {
                    model.Items.Add(name);
                }
            }

            model.IsDropDownOpen = true;
        }));
        load.IsEnabled = info.HasKey || choice.Id == "custom";
        panel.Children.Add(Ui.Row(8, model, load));
        panel.Children.Add(Ui.Muted("Automatic takes the first model your account offers from a short built-in list. The list's order has not been compared by testing."));

        ProviderUpdate Update()
        {
            var text = (model.SelectedItem as string ?? model.Text).Trim();
            return new ProviderUpdate(
                choice.Id,
                Model: text == ProviderChoice.Automatic ? "" : text,
                BaseUrl: choice.Id == "custom" && address.Text.Trim() != info.BaseUrl ? address.Text.Trim() : null,
                Key: key.Password.Trim().Length > 0 ? key.Password.Trim() : null);
        }

        panel.Children.Add(Ui.Row(
            8,
            Ui.Button("3. Save and use for reports", "SaveProvider", () => _shell.Do(async () =>
            {
                if (!await _shell.Confirm($"Use {choice.Name}?", ProviderChoice.ChargeWarning(choice.Name) + "\n\n" + ProviderChoice.WhatIsSent, "Use it"))
                {
                    return;
                }

                var saved = await _shell.Api.ChangeSettings(choice.Id, Update());
                key.Password = "";
                Show(saved);
                _shell.Say("Saved. The key is encrypted for your Windows account.", InfoBarSeverity.Success);
            }), accent: true),
            Ui.Button("Test", "TestProvider", () => _shell.Do(async () =>
            {
                var result = await _shell.Api.TestProvider(choice.Id);
                _shell.Say(result.Message, result.Ok ? InfoBarSeverity.Success : InfoBarSeverity.Error);
            }))));
        return panel;
    }

    private async Task SignIn()
    {
        if (!await _shell.Confirm("Sign in with OpenRouter?", ProviderChoice.ChargeWarning("OpenRouter") + "\n\n" + ProviderChoice.WhatIsSent, "Open my browser"))
        {
            return;
        }

        var url = await _shell.Api.ConnectOpenRouter();
        await Windows.System.Launcher.LaunchUriAsync(new Uri(url));
        _shell.Say("Finish signing in in your browser.", InfoBarSeverity.Informational);
        var status = await _shell.Api.ConnectStatus();
        while (status.State == "waiting" && IsLoaded)
        {
            await Task.Delay(1000);
            status = await _shell.Api.ConnectStatus();
        }

        if (status.State == "connected")
        {
            _shown = "openrouter";
            Show(await _shell.Api.ChangeSettings("openrouter"));
            _shell.Say("Connected to OpenRouter.", InfoBarSeverity.Success);
        }
        else if (status.State == "failed")
        {
            _shell.Say(status.Message ?? "The sign-in did not finish.", InfoBarSeverity.Error);
        }
    }

    private StackPanel FundData()
    {
        var status = Ui.Text("").Id("FundData");
        async Task Refresh()
        {
            var info = await _shell.Api.Ingestion();
            status.Text = info.Run is { } run
                ? $"{info.Schemes} funds. Last download: {run.Status}, {run.Succeeded} of {run.Total} fetched, started {run.StartedAt.ToLocalTime():g}."
                : $"{info.Schemes} funds. Nothing has been downloaded yet.";
        }

        _shell.Do(Refresh);
        return Ui.Column(
            8,
            Ui.Heading("Mutual fund prices", 16),
            Ui.Muted("Kept on this PC and updated daily while AIFRS is open."),
            status,
            Ui.Row(
                8,
                Ui.Button("Update now", "UpdateData", () => _shell.Do(async () =>
                {
                    await _shell.Api.StartIngestion();
                    await Refresh();
                })),
                Ui.Button("Refresh", "RefreshData", () => _shell.Do(Refresh))));
    }
}

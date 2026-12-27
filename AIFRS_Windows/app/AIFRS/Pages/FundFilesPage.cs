using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;

namespace AIFRS.Pages;

/// <summary>Opening a fund house's portfolio file, and every house's page.</summary>
internal sealed partial class FundFilesPage : UserControl
{
    private readonly IShell _shell;

    public FundFilesPage(IShell shell)
    {
        _shell = shell;
        Loaded += (_, _) => _shell.Load(this, "Loading fund houses…", Load);
    }

    private async Task Load()
    {
        var list = await _shell.Api.FundHouses();
        var column = Ui.Column(
            10,
            Ui.Heading("Fund files", 22),
            Ui.Text(FundFiles.Explanation),
            Chooser(_shell, null, () => _shell.Go(new FundFilesPage(_shell))));
        if (list.Opened.Count > 0)
        {
            column.Children.Add(Ui.Heading("Files you have opened", 18));
            foreach (var scheme in list.Opened)
            {
                column.Children.Add(Ui.Text($"{scheme.Name}, as on {scheme.AsOf}"));
            }
        }

        column.Children.Add(Ui.Heading("Fund houses' pages", 18));
        column.Children.Add(Ui.Muted(FundFiles.LinkRule));
        for (var i = 0; i < list.Houses.Count; i++)
        {
            var house = list.Houses[i];
            column.Children.Add(House(house.Name, house, FundFiles.Link(house.Url), $"HouseLink_{i}"));
        }

        Content = Ui.Page(column.Id("FundFiles"));
    }

    /// <summary>A heading, the page's full address to click, and what to do there.</summary>
    internal static StackPanel House(string heading, FundHouse house, Uri? link, string id)
    {
        var column = Ui.Column(2, Ui.Text(heading));
        if (link is not null)
        {
            column.Children.Add(new HyperlinkButton { Content = link.AbsoluteUri, NavigateUri = link, Padding = new Thickness(0) }.Id(id));
        }

        if (house.Note is { } note)
        {
            column.Children.Add(Ui.Muted(note));
        }

        return column;
    }

    /// <summary>A box for the file's place, a button to choose it and one to read it.</summary>
    internal static StackPanel Chooser(IShell shell, string? session, Action opened)
    {
        var path = new TextBox { Header = "Portfolio file (.xlsx)", Width = 460 }.Id("HoldingsPath");
        var choose = Ui.Button("Choose a file…", "ChooseHoldings", () => shell.Do(async () =>
        {
            var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.Downloads };
            picker.FileTypeFilter.Add(".xlsx");
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(shell.Window));
            if (await picker.PickSingleFileAsync() is { } file)
            {
                path.Text = file.Path;
            }
        }));
        var open = Ui.Button("Open the downloaded file", "OpenHoldings", () => shell.Do(async () =>
        {
            var result = await shell.Api.OpenHoldings(path.Text.Trim().Trim('"'), session);
            shell.Say(FundFiles.Summary(result), InfoBarSeverity.Success);
            opened();
        }), accent: true);
        choose.VerticalAlignment = open.VerticalAlignment = VerticalAlignment.Bottom;
        return Ui.Row(8, path, choose, open);
    }
}

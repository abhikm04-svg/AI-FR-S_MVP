using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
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
            Ui.Heading("Fund files", 22).Id("FundFiles"),
            Ui.Text(FundFiles.Explanation),
            Chooser(_shell, null, () => _shell.Go(new FundFilesPage(_shell))));
        if (list.Opened.Count > 0)
        {
            column.Children.Add(Ui.Heading("Files you have opened", 18));
            for (var i = 0; i < list.Opened.Count; i++)
            {
                var scheme = list.Opened[i];
                var remove = Ui.Button("Remove", $"RemoveHoldings_{i}", () => _shell.Do(async () =>
                {
                    await _shell.Api.RemoveHoldings(scheme.Name);
                    _shell.Say($"Removed {scheme.Name}. Analyses that used it show the fund as unknown again.", InfoBarSeverity.Success);
                    _shell.Go(new FundFilesPage(_shell));
                }));
                column.Children.Add(Ui.Row(8, Ui.Text($"{scheme.Name}, as on {Format.Day(scheme.AsOf ?? "")}"), remove));
            }
        }

        var search = new TextBox { Header = "Find a fund house", Width = 320, HorizontalAlignment = HorizontalAlignment.Left }.Id("HouseSearch");
        var houses = Ui.Column(10);
        void Fill()
        {
            houses.Children.Clear();
            foreach (var (heading, group) in FundFiles.Grouped(list.Houses, search.Text))
            {
                houses.Children.Add(Ui.Heading(heading, 18));
                foreach (var house in group)
                {
                    // Numbered by place in the whole list, so a house keeps its name in a search.
                    houses.Children.Add(House(house.Name, house, FundFiles.Link(house.Url), $"HouseLink_{list.Houses.IndexOf(house)}"));
                }
            }

            if (houses.Children.Count == 0)
            {
                houses.Children.Add(Ui.Muted("No fund house has that in its name."));
            }
        }

        search.TextChanged += (_, _) => Fill();
        column.Children.Add(search);
        column.Children.Add(Ui.Muted(FundFiles.LinkRule));
        column.Children.Add(houses);
        Fill();

        Content = Ui.Page(column);
    }

    /// <summary>A heading, a link to the page with its address on hover, and what to do there.</summary>
    internal static StackPanel House(string heading, FundHouse house, Uri? link, string id)
    {
        var column = Ui.Column(2, Ui.Text(heading));
        if (link is not null)
        {
            var open = new HyperlinkButton { Content = "Open the page on " + link.Host, NavigateUri = link, Padding = new Thickness(0) }.Id(id);
            AutomationProperties.SetName(open, $"{heading}: open {link.AbsoluteUri}");
            ToolTipService.SetToolTip(open, link.AbsoluteUri);
            column.Children.Add(open);
        }

        if (house.Note is { } note)
        {
            column.Children.Add(Ui.Muted(note));
        }

        return column;
    }

    /// <summary>A box for the file's place; what the file holds is shown before it is used.</summary>
    internal static StackPanel Chooser(IShell shell, string? session, Action opened)
    {
        var path = new TextBox { Header = "Portfolio file (.xlsx)", Width = 460, HorizontalAlignment = HorizontalAlignment.Left }.Id("HoldingsPath");
        var found = Ui.Column(6);
        string Typed() => path.Text.Trim().Trim('"');
        // WinUI raises TextChanged late, so it can arrive after the file has been opened:
        // the preview goes only when the box no longer names the file it shows.
        var shown = "";
        path.TextChanged += (_, _) =>
        {
            if (Typed() != shown)
            {
                found.Children.Clear();
            }
        };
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
            found.Children.Clear();
            var file = shown = Typed();
            var seen = await shell.Api.OpenHoldings(file, session, use: false);
            found.Children.Add(Ui.Text(FundFiles.Summary(seen)).Id("HoldingsFound"));
            if (FundFiles.Usable(seen))
            {
                found.Children.Add(Ui.Button("Use these holdings", "UseHoldings", () => shell.Do(async () =>
                {
                    var used = await shell.Api.OpenHoldings(file, session, use: true);
                    shell.Say(FundFiles.Summary(used), FundFiles.FilledNothing(used) ? InfoBarSeverity.Warning : InfoBarSeverity.Success);
                    opened();
                }), accent: true));
            }
        }), accent: true);
        choose.VerticalAlignment = open.VerticalAlignment = VerticalAlignment.Bottom;
        return Ui.Column(8, Ui.Row(8, path, choose, open), found);
    }
}

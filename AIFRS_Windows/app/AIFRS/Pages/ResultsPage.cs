using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.ApplicationModel.DataTransfer;

namespace AIFRS.Pages;

internal sealed partial class ResultsPage : UserControl
{
    private readonly IShell _shell;
    private readonly string _id;

    public ResultsPage(IShell shell, string id)
    {
        _shell = shell;
        _id = id;
        Loaded += (_, _) => _shell.Load(this, "Loading results…", Load);
    }

    private async Task Load()
    {
        var session = await _shell.Api.Session(_id);
        if (session.Status != "completed")
        {
            var failed = session.Status == "failed";
            Content = Ui.Page(Ui.Column(
                12,
                Ui.Heading(failed ? "This analysis didn't finish" : "This analysis is still running", 20),
                Ui.Text(failed ? session.ErrorMessage ?? "The analysis could not be completed." : ""),
                failed
                    ? Ui.Button("Adjust your profile and try again", "TryAgain", () => _shell.Go(new ProfilePage(_shell)))
                    : Ui.Button("Watch its progress", "Watch", () => _shell.Go(new RunPage(_shell, _id)))));
            return;
        }

        var column = Ui.Column(10).Id("ResultsRoot");
        column.Children.Add(Ui.Row(
            8,
            Ui.Muted($"Generated {Format.Ago(session.CreatedAt, DateTimeOffset.UtcNow)}"),
            Ui.Button("Copy report", "CopyReport", () => _shell.Do(() => Copy(session))),
            Ui.Button("Save report…", "SaveReport", () => _shell.Do(() => Save(session)))));
        // Filled once the sections are there to jump to, and placed under the summary.
        var jumps = Ui.Row(4);
        var summarised = false;
        var prices = Ui.Column(10);
        var files = Ui.Column(10);
        Overlap? unknown = null;
        foreach (var block in Results.Build(session, history: null))
        {
            if (block is PriceSection section)
            {
                Fill(prices, section.Blocks);
                column.Children.Add(prices);
            }
            else if (block is HoldingsFiles holdings)
            {
                unknown = holdings.Overlap;
                column.Children.Add(files);
            }
            else
            {
                var drawn = BlockView.Draw(block);
                column.Children.Add(drawn);
                if (block is Cards && !summarised)
                {
                    summarised = true;
                    column.Children.Add(jumps);
                }
                else if (block is AIFRS.Core.Section heading && Look.Jump(heading.Text) is { } label)
                {
                    var jump = new HyperlinkButton { Content = label }.Id($"Jump-{jumps.Children.Count}");
                    // "Portfolio" alone is also the menu's own item; this says where the link goes.
                    Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(jump, "Go to " + heading.Text);
                    jump.Click += (_, _) => drawn.StartBringIntoView(new BringIntoViewOptions { VerticalAlignmentRatio = 0 });
                    jumps.Children.Add(jump);
                }
            }
        }

        if (!summarised)
        {
            column.Children.Insert(1, jumps);
        }

        // The report is on this PC and shows at once; the prices may need the market again.
        Content = Ui.Page(column);
        // Above the closing disclaimer, which stays last.
        var sliders = Ui.Column(10);
        column.Children.Insert(column.Children.Count - 2, sliders);
        if (session.Backtest?.GoalOutcome is { ProbabilityOfTarget: not null, TargetInr: not null })
        {
            var name = new TextBox { Header = "Name for this plan", Text = session.Goal, MaxLength = 80, Width = 320, HorizontalAlignment = HorizontalAlignment.Left }.Id("PlanName");
            var save = Ui.Button("Save as a plan", "SavePlan", () => _shell.Do(async () =>
            {
                var plan = await _shell.Api.SavePlan(_id, name.Text);
                _shell.Go(new PlanPage(_shell, plan));
            }));
            save.VerticalAlignment = VerticalAlignment.Bottom;
            sliders.Children.Add(Ui.Row(8, name, save));
        }

        var whatIf = Ui.Column(10);
        sliders.Children.Add(whatIf);
        if (unknown is not null)
        {
            await FillHoldings(files, unknown);
        }

        await WhatIfPanel.Fill(whatIf, _shell, _id);
        Dictionary<string, List<PricePoint>> history;
        try
        {
            history = await _shell.Api.PriceHistory(_id);
        }
        catch (ApiException)
        {
            history = [];
        }

        Fill(prices, Results.PriceChart(session, history));
    }

    /// <summary>Each unknown fund's house and page, and the way to open its file.</summary>
    private async Task FillHoldings(StackPanel panel, Overlap overlap)
    {
        var list = await _shell.Api.FundHouses();
        panel.Children.Add(Ui.Muted(FundFiles.Explanation + " " + FundFiles.LinkRule));
        var funds = FundFiles.Unknown(overlap, list);
        for (var i = 0; i < funds.Count; i++)
        {
            var house = funds[i].House;
            panel.Children.Add(FundFilesPage.House($"{funds[i].Fund} ({house.Name})", house, funds[i].Link, $"OverlapLink_{i}"));
        }

        panel.Children.Add(FundFilesPage.Chooser(_shell, _id, () => _shell.Go(new ResultsPage(_shell, _id))));
    }

    private static void Fill(StackPanel panel, IReadOnlyList<AIFRS.Core.Block> blocks)
    {
        panel.Children.Clear();
        foreach (var block in blocks)
        {
            panel.Children.Add(BlockView.Draw(block));
        }
    }

    private Task Copy(SessionDetail session)
    {
        var data = new DataPackage();
        data.SetText(Results.Export(session));
        Clipboard.SetContent(data);
        Clipboard.Flush();
        _shell.Say("Report copied, with its disclaimer.", InfoBarSeverity.Success);
        return Task.CompletedTask;
    }

    private async Task Save(SessionDetail session)
    {
        var picker = new Microsoft.Windows.Storage.Pickers.FileSavePicker(_shell.Window.AppWindow.Id)
        {
            SuggestedFileName = "aifrs-report",
        };
        picker.FileTypeChoices.Add("Markdown", [".md"]);
        picker.FileTypeChoices.Add("Text", [".txt"]);
        if (await picker.PickSaveFileAsync() is { } file)
        {
            await File.WriteAllTextAsync(file.Path, Results.Export(session));
            _shell.Say($"Report saved to {file.Path}", InfoBarSeverity.Success);
        }
    }
}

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
        Content = Ui.Page(Ui.Text("Loading results…"));
        Loaded += (_, _) => _shell.Do(Load);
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

        Dictionary<string, List<PricePoint>> history;
        try
        {
            history = await _shell.Api.PriceHistory(_id);
        }
        catch (ApiException)
        {
            // The report stands without the price chart, which needs the market again.
            history = [];
        }

        var column = Ui.Column(10).Id("ResultsRoot");
        column.Children.Add(Ui.Row(
            8,
            Ui.Muted($"Generated {Format.Ago(session.CreatedAt, DateTimeOffset.UtcNow)}"),
            Ui.Button("Copy report", "CopyReport", () => Copy(session)),
            Ui.Button("Save report…", "SaveReport", () => _shell.Do(() => Save(session)))));
        foreach (var block in Results.Build(session, history))
        {
            column.Children.Add(BlockView.Draw(block));
        }

        Content = Ui.Page(column);
    }

    private void Copy(SessionDetail session)
    {
        var data = new DataPackage();
        data.SetText(Results.Export(session));
        Clipboard.SetContent(data);
        Clipboard.Flush();
        _shell.Say("Report copied, with its disclaimer.", InfoBarSeverity.Success);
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

using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

internal sealed partial class HistoryPage : UserControl
{
    private readonly IShell _shell;

    public HistoryPage(IShell shell)
    {
        _shell = shell;
        Content = Ui.Page(Ui.Text("Loading history…"));
        Loaded += (_, _) => _shell.Do(Load);
    }

    private async Task Load()
    {
        var sessions = await _shell.Api.Sessions();
        var column = Ui.Column(8, Ui.Heading("Past runs", 28));
        if (sessions.Count == 0)
        {
            column.Children.Add(Ui.Text("No past analysis runs yet. Start one under New analysis.").Id("NoHistory"));
        }

        foreach (var session in sessions)
        {
            var id = session.Id;
            UIElement page() => session.Status == "completed" ? new ResultsPage(_shell, id) : new RunPage(_shell, id);
            column.Children.Add(Ui.Card(Ui.Row(
                24,
                new TextBlock { Text = session.Goal, Width = 240, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center },
                new TextBlock { Text = session.Status, Width = 90, VerticalAlignment = VerticalAlignment.Center },
                new TextBlock { Text = session.CreatedAt.ToLocalTime().ToString("g"), Width = 180, VerticalAlignment = VerticalAlignment.Center },
                Ui.Button("View", "View-" + id, () => _shell.Go(page())))));
        }

        Content = Ui.Page(column);
    }
}

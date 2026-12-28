using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

internal sealed partial class HistoryPage : UserControl
{
    private readonly IShell _shell;

    public HistoryPage(IShell shell)
    {
        _shell = shell;
        Loaded += (_, _) => _shell.Load(this, "Loading history…", Load);
    }

    private async Task Load()
    {
        var sessions = await _shell.Api.Sessions();
        var column = Ui.Column(8, Ui.Heading("Past runs", 28));
        if (sessions.Count == 0)
        {
            column.Children.Add(Ui.Empty(
                "\uE81C",
                Ui.Text("No past analysis runs yet.").Id("NoHistory"),
                Ui.Button("Start an analysis", "StartAnalysis", () => _shell.Go(new ProfilePage(_shell)), accent: true)));
        }

        var rows = sessions.Select(Row).ToList();
        if (sessions.Count > History.FilterFrom)
        {
            var filter = new TextBox { Header = "Find by goal, status or what was asked", MaxWidth = 420, HorizontalAlignment = HorizontalAlignment.Left }.Id("HistoryFilter");
            filter.TextChanged += (_, _) =>
            {
                for (var i = 0; i < rows.Count; i++)
                {
                    rows[i].Visibility = History.Matches(sessions[i], filter.Text) ? Visibility.Visible : Visibility.Collapsed;
                }
            };
            column.Children.Add(filter);
        }

        foreach (var row in rows)
        {
            column.Children.Add(row);
        }

        Content = Ui.Page(column);
    }

    /// <summary>One analysis; pressing anywhere on it opens it.</summary>
    private Button Row(SessionSummary session)
    {
        var id = session.Id;
        var when = Format.Moment(session.CreatedAt.ToLocalTime().DateTime);
        var asked = History.Asked(session);
        var row = new Button
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Padding = new Thickness(16, 12, 16, 12),
            Content = Ui.Column(
                4,
                Ui.Text($"{session.Goal} · {History.Status(session.Status)} · {when}"),
                Ui.Muted(asked)),
        }.Id("View-" + id);
        AutomationProperties.SetName(row, $"View {session.Goal}, {History.Status(session.Status)}, {when}, {asked}");
        row.Click += (_, _) => _shell.Go(session.Status == "completed" ? new ResultsPage(_shell, id) : new RunPage(_shell, id));
        return row;
    }
}

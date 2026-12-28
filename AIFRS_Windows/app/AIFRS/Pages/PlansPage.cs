using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

/// <summary>The saved plans, and whether to be reminded of check-ins.</summary>
internal sealed partial class PlansPage : UserControl
{
    private readonly IShell _shell;

    public PlansPage(IShell shell)
    {
        _shell = shell;
        Loaded += (_, _) => _shell.Load(this, "Loading plans…", Load);
    }

    private async Task Load()
    {
        var list = await _shell.Api.Plans();
        var column = Ui.Column(8, Ui.Heading("Plans", 28));
        if (list.Plans.Count == 0)
        {
            column.Children.Add(Ui.Empty(
                "\uE787",
                Ui.Text("No plans yet. Open an analysis with a target and choose Save as a plan.").Id("NoPlans"),
                Ui.Button("Start an analysis", "StartAnalysis", () => _shell.Go(new ProfilePage(_shell)), accent: true)));
        }

        foreach (var plan in list.Plans)
        {
            var id = plan.Id;
            var note = plan.Due ? "Check-in due" : plan.LastEntry is { } last ? $"Last entry {Format.Day(last)}" : "No entries yet";
            column.Children.Add(Ui.Card(Ui.Row(
                24,
                new TextBlock { Text = plan.Name, Width = 240, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center },
                new TextBlock { Text = $"Goal date {Format.Day(plan.GoalDate)}", Width = 180, VerticalAlignment = VerticalAlignment.Center },
                new TextBlock { Text = note, Width = 180, VerticalAlignment = VerticalAlignment.Center },
                Ui.Button("Open", "Open-" + id, () => _shell.Go(new PlanPage(_shell, id))))));
        }

        var reminders = new CheckBox
        {
            Content = "Remind me on opening, six months after a plan's last entry",
            IsChecked = list.Reminders,
        }.Id("Reminders");
        reminders.Click += (_, _) => _shell.Do(() => _shell.Api.SetReminders(reminders.IsChecked == true));
        column.Children.Add(reminders);
        Content = Ui.Page(column);
    }
}

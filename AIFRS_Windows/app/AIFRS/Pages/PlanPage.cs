using System.Globalization;
using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

/// <summary>One plan: where it stands, its progress and the entries.</summary>
internal sealed partial class PlanPage : UserControl
{
    private readonly IShell _shell;
    private readonly string _id;

    public PlanPage(IShell shell, string id)
    {
        _shell = shell;
        _id = id;
        Loaded += (_, _) => _shell.Load(this, "Loading the plan…", async () => Show(await _shell.Api.Plan(_id)));
    }

    private void Show(Plan plan)
    {
        var summary = Ui.Heading(Plans.Summary(plan), 17).Id("PlanSummary");
        AutomationProperties.SetLiveSetting(summary, AutomationLiveSetting.Polite);
        var column = Ui.Column(10, Ui.Heading(plan.Name, 28), summary);

        static TextBox Box(string header, string id, string text) =>
            new TextBox { Header = header, Text = text, Width = 200, HorizontalAlignment = HorizontalAlignment.Left }.Id(id);
        var today = Format.Day(DateTime.Now);
        var date = Box("Date (like 31 Mar 2027)", "EntryDate", today);
        var value = Box("Worth on that date (₹)", "EntryValue", "");
        var invested = Box("Put in up to then (₹)", "EntryInvested", "");
        static StackPanel Written(TextBox box)
        {
            var line = Ui.Muted("").Id("Echo-" + Microsoft.UI.Xaml.Automation.AutomationProperties.GetAutomationId(box));
            void Write()
            {
                line.Text = ProfileForm.Echo(box.Text);
                line.Visibility = line.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
            }

            box.TextChanged += (_, _) => Write();
            Write();
            return Ui.Column(4, box, line);
        }

        long? correcting = null;
        var save = Ui.Button("Add entry", "SaveEntry", () => _shell.Do(async () =>
        {
            var (entry, error) = Plans.Entry(date.Text, value.Text, invested.Text);
            if (entry is null)
            {
                _shell.Say(error!, InfoBarSeverity.Warning);
                return;
            }

            Show(await _shell.Api.PutEntry(_id, correcting, entry));
        }), accent: true);
        save.VerticalAlignment = VerticalAlignment.Top;
        save.Margin = new Thickness(0, 28, 0, 0);
        // A nought too many changes where the plan stands, so each amount is written out.
        column.Children.Add(Ui.Row(8, date, Written(value), Written(invested), save));

        foreach (var entry in plan.Entries)
        {
            var chosen = entry;
            column.Children.Add(Ui.Row(
                8,
                new TextBlock { Text = $"{Format.Day(entry.Date)}: {Format.Inr(entry.Value)}", Width = 260, VerticalAlignment = VerticalAlignment.Center },
                Ui.Button("Correct", "Correct-" + entry.Id, () =>
                {
                    correcting = chosen.Id;
                    date.Text = Format.Day(chosen.Date);
                    value.Text = chosen.Value.ToString(CultureInfo.InvariantCulture);
                    invested.Text = chosen.Invested.ToString(CultureInfo.InvariantCulture);
                    save.Content = "Save correction";
                }),
                Ui.Button("Delete", "Delete-" + entry.Id, () => _shell.Do(async () => Show(await _shell.Api.DeleteEntry(_id, chosen.Id))))));
        }

        foreach (var block in Plans.Build(plan))
        {
            column.Children.Add(BlockView.Draw(block));
        }

        var sure = false;
        Button? remove = null;
        remove = Ui.Button("Delete this plan", "DeletePlan", () => _shell.Do(async () =>
        {
            if (!sure)
            {
                sure = true;
                remove!.Content = "Press again to delete this plan and its entries";
                return;
            }

            await _shell.Api.DeletePlan(_id);
            _shell.Go(new PlansPage(_shell));
        }));
        column.Children.Add(remove);
        Content = Ui.Page(column);
    }
}

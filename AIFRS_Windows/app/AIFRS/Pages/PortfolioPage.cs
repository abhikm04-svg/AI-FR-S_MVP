using System.Globalization;
using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;

namespace AIFRS.Pages;

/// <summary>Import a statement, check it, and see how the holdings stand.</summary>
internal sealed partial class PortfolioPage : UserControl
{
    private readonly IShell _shell;

    public PortfolioPage(IShell shell)
    {
        _shell = shell;
        Loaded += (_, _) => _shell.Load(this, "Loading your portfolio…", async () => Show(await _shell.Api.Portfolio()));
    }

    private static TextBox Box(string header, string id, string text = "", double width = 200) =>
        new TextBox { Header = header, Text = text, Width = width }.Id(id);

    private static void Draw(Panel into, IReadOnlyList<Block> blocks)
    {
        into.Children.Clear();
        foreach (var block in blocks)
        {
            into.Children.Add(BlockView.Draw(block));
        }
    }

    private void Show(Held held)
    {
        var column = Ui.Column(12, Ui.Heading("Your portfolio", 28), Ui.Muted(Portfolios.Privacy));
        if (held.Holdings.Count == 0)
        {
            column.Children.Add(Ui.Empty(
                "\uE8F1", Ui.Text("No statement has been imported. Choose your statement file below to start.").Id("NoPortfolio")));
        }

        column.Children.Add(Import(held.Holdings.Count > 0));
        if (held.Holdings.Count == 0)
        {
            Content = Ui.Page(column);
            return;
        }

        if (held.Temporary)
        {
            column.Children.Add(Ui.Text("This PC could not encrypt your portfolio, so it is kept only until the app closes."));
        }

        var report = Ui.Column(10);
        var summary = Ui.Heading("Working out how your holdings stand…", 17).Id("PortfolioSummary");
        column.Children.Add(summary);
        column.Children.Add(report);
        var checkIn = Ui.Column(8);
        _shell.Do(async () =>
        {
            var made = await _shell.Api.HoldingsReport();
            Draw(report, Portfolios.Build(made));
            summary.Text = $"{Format.Inr(made.TotalValue)} in {made.Holdings.Count} holdings";
            var plans = await _shell.Api.Plans();
            if (plans.Plans.Count > 0)
            {
                CheckIn(checkIn, made, plans.Plans);
            }
        });
        column.Children.Add(checkIn);

        column.Children.Add(Costs(held));
        column.Children.Add(Goal(held));
        column.Children.Add(Commentary());

        var sure = false;
        Button? remove = null;
        remove = Ui.Button("Delete the imported portfolio", "DeletePortfolio", () => _shell.Do(async () =>
        {
            if (!sure)
            {
                sure = true;
                remove!.Content = "Press again to delete it from this PC";
                return;
            }

            await _shell.Api.DeletePortfolio();
            Show(new Held());
        }));
        column.Children.Add(remove);
        Content = Ui.Page(column);
    }

    /// <summary>Offers today's value as a check-in of a saved plan.</summary>
    private void CheckIn(StackPanel into, HoldingsReport made, IReadOnlyList<PlanListed> plans)
    {
        var (today, worth, put) = Portfolios.CheckIn(made, DateOnly.FromDateTime(DateTime.Now));
        var plan = new ComboBox { Header = "Plan", MinWidth = 220 }.Id("CheckInPlan");
        foreach (var listed in plans)
        {
            plan.Items.Add(listed.Name);
        }

        plan.SelectedIndex = 0;
        var date = Box("Date (like 31 Mar 2027)", "CheckInDate", Format.Day(today), 160);
        var value = Box("Worth (₹)", "CheckInValue", worth, 140);
        var invested = Box("Put in up to then (₹)", "CheckInInvested", put, 160);
        var record = Ui.Button("Record check-in", "RecordCheckIn", () => _shell.Do(async () =>
        {
            var (entry, error) = Plans.Entry(date.Text, value.Text, invested.Text);
            if (entry is null)
            {
                _shell.Say(error!, InfoBarSeverity.Warning);
                return;
            }

            var chosen = plans[plan.SelectedIndex];
            await _shell.Api.PutEntry(chosen.Id, null, entry);
            _shell.Go(new PlanPage(_shell, chosen.Id));
        }));
        record.VerticalAlignment = VerticalAlignment.Top;
        record.Margin = new Thickness(0, 28, 0, 0);
        into.Children.Add(Ui.Heading("Record this value in a plan", 18));
        into.Children.Add(Ui.Muted("If these holdings are for a saved plan. Leave out what does not belong to it."));
        into.Children.Add(Ui.Row(8, plan, date, Ui.Written(value), Ui.Written(invested), record));
    }

    private StackPanel Import(bool another)
    {
        var path = Box("Statement file (PDF)", "StatementPath", width: 460);
        var password = new PasswordBox { Header = "Its password", Width = 220, HorizontalAlignment = HorizontalAlignment.Left }.Id("StatementPassword");
        var browse = Ui.Button("Choose a file…", "ChooseStatement", () => _shell.Do(async () =>
        {
            var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.Downloads };
            picker.FileTypeFilter.Add(".pdf");
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(_shell.Window));
            if (await picker.PickSingleFileAsync() is { } file)
            {
                path.Text = file.Path;
            }
        }));
        var read = Ui.Button("Read statement", "ReadStatement", () => _shell.Do(async () =>
        {
            var statement = await _shell.Api.ReadStatement(path.Text.Trim().Trim('"'), password.Password);
            password.Password = "";
            Review(new StatementReview(statement));
        }), accent: true);
        browse.VerticalAlignment = read.VerticalAlignment = VerticalAlignment.Bottom;
        return Ui.Column(
            8,
            Ui.Heading(another ? "Import a newer statement" : "Import a statement", 18),
            Ui.Muted("A consolidated account statement (CAS) from CAMS or KFintech (detailed is best), NSDL or CDSL."),
            Ui.Row(8, path, browse),
            Ui.Row(8, password, read));
    }

    /// <summary>What was read, to check and correct before any of it is kept.</summary>
    private void Review(StatementReview review)
    {
        var totals = Ui.Text(review.Totals).Id("ReviewTotals");
        var rows = Ui.Column(6);
        var typed = new List<(string Isin, TextBox Units)>();
        var named = new List<(string Isin, TextBox Name)>();

        string? Apply()
        {
            named.ForEach(n => review.SetName(n.Isin, n.Name.Text));
            return typed.Select(t => review.SetUnits(t.Isin, t.Units.Text)).FirstOrDefault(p => p is not null);
        }

        void List()
        {
            rows.Children.Clear();
            typed.Clear();
            named.Clear();
            foreach (var holding in review.Holdings)
            {
                var chosen = holding;
                var units = Box("Units", "Units-" + holding.Isin, holding.Units.ToString(CultureInfo.InvariantCulture), 140);
                typed.Add((holding.Isin, units));
                var remove = Ui.Button("Remove", "Remove-" + holding.Isin, () =>
                {
                    Apply();
                    review.Remove(chosen.Isin);
                    totals.Text = review.Totals;
                    List();
                });
                remove.VerticalAlignment = VerticalAlignment.Bottom;
                var value = Ui.Text($"{holding.Name} ({holding.Isin})\n{(holding.Value is null ? "No value" : Format.Inr(holding.Value))}");
                value.Width = 420;
                rows.Children.Add(Ui.Row(8, value, units, remove));
                if (holding.ReadAs is { } printed)
                {
                    rows.Children.Add(Ui.Muted("As printed: " + printed));
                }

                if (holding.Unnamed)
                {
                    var given = Box("Name it (optional)", "Name-" + holding.Isin, width: 420);
                    named.Add((holding.Isin, given));
                    rows.Children.Add(given);
                }

                foreach (var check in holding.Checks)
                {
                    rows.Children.Add(Ui.Muted(check));
                }
            }
        }

        List();
        var isin = Box("ISIN", "AddIsin", width: 160);
        var name = Box("Name", "AddName", width: 260);
        var count = Box("Units", "AddUnits", width: 120);
        var add = Ui.Button("Add holding", "AddHolding", () =>
        {
            Apply();
            if (review.Add(isin.Text, name.Text, count.Text) is { } problem)
            {
                _shell.Say(problem, InfoBarSeverity.Warning);
                return;
            }

            isin.Text = name.Text = count.Text = "";
            totals.Text = review.Totals;
            List();
        });
        add.VerticalAlignment = VerticalAlignment.Bottom;

        var column = Ui.Column(
            10,
            Ui.Heading("Check what was read", 24),
            Ui.Muted("Nothing is kept until you press “Use these holdings”."),
            totals,
            rows,
            Ui.Row(8, isin, name, count, add));
        if (review.Unmatched.Count > 0)
        {
            column.Children.Add(Ui.Heading("Lines that were not understood", 16));
            column.Children.Add(BlockView.Draw(new Bullets(review.Unmatched)));
        }

        column.Children.Add(Ui.Row(
            8,
            Ui.Button("Use these holdings", "UseStatement", () => _shell.Do(async () =>
            {
                if (Apply() is { } problem)
                {
                    _shell.Say(problem, InfoBarSeverity.Warning);
                    return;
                }

                Show(await _shell.Api.ImportStatement(review.Corrected));
            }), accent: true),
            Ui.Button("Cancel", "CancelImport", () => _shell.Go(new PortfolioPage(_shell)))));
        Content = Ui.Page(column);
    }

    /// <summary>For holdings whose statement does not say what was paid.</summary>
    private Expander Costs(Held held)
    {
        var rows = Ui.Column(6, Ui.Muted("Type what you paid for a holding to see its gain. Leave it blank to use the statement's figure."));
        foreach (var holding in held.Holdings)
        {
            var isin = holding.Isin;
            var box = Box(holding.Name, "Cost-" + isin, holding.TypedCost?.ToString(CultureInfo.InvariantCulture) ?? "", 420);
            var save = Ui.Button("Save", "SaveCost-" + isin, () => _shell.Do(async () =>
            {
                if (Portfolios.WithCost(held, isin, box.Text) is not { } holdings)
                {
                    _shell.Say("Enter what you paid in rupees, or leave it blank.", InfoBarSeverity.Warning);
                    return;
                }

                Show(await _shell.Api.CorrectPortfolio(holdings));
            }));
            save.VerticalAlignment = VerticalAlignment.Bottom;
            rows.Children.Add(Ui.Row(8, box, save));
        }

        return new Expander { Header = "What you paid", Content = rows }.Id("PaidSection");
    }

    private StackPanel Goal(Held held)
    {
        var form = new ProfileForm { GoalType = "retirement", ShowAfterTax = true };
        var chosen = held.Holdings.Where(h => h.Units > 0)
            .Select(h => (h.Isin, Box: new CheckBox { Content = h.Name, IsChecked = true }.Id("Use-" + h.Isin)))
            .ToList();
        var goal = new ComboBox { Header = "Financial goal", MinWidth = 260 }.Id("HeldGoal");
        foreach (var option in ProfileForm.GoalOptions)
        {
            goal.Items.Add(option.Label);
        }

        goal.SelectedItem = ProfileForm.GoalOptions.First(g => g.Value == form.GoalType).Label;
        var horizon = Box("Years", "HeldHorizon", form.Horizon, 100);
        var target = Box("Target amount (₹, optional)", "HeldTarget");
        var sip = Box("Monthly investment (₹, optional)", "HeldSip");
        var stepUp = Box("Yearly step-up (%, optional)", "HeldStepUp");
        var inflation = Box("Inflation a year (%)", "HeldInflation", form.Inflation, 140);
        var todays = new CheckBox { Content = "My target is in today's rupees" }.Id("HeldTodays");
        var basis = Ui.Muted("").Id("HeldInflationBasis");
        var slab = new ComboBox { Header = "Your income tax slab (%)", MinWidth = 260 }.Id("HeldSlab");
        foreach (var option in ProfileForm.SlabOptions)
        {
            slab.Items.Add(option);
        }

        slab.SelectedItem = form.Slab;
        var result = Ui.Column(10);
        var summary = Ui.Heading("", 17).Id("HeldGoalSummary");

        var test = Ui.Button("Test these holdings against the goal", "TestGoal", () => _shell.Do(async () =>
        {
            form.GoalType = ProfileForm.GoalOptions.First(g => g.Label == (string)goal.SelectedItem).Value;
            (form.Horizon, form.TargetAmount, form.MonthlySip, form.StepUp, form.Inflation) =
                (horizon.Text, target.Text, sip.Text, stepUp.Text, inflation.Text);
            form.TargetInTodaysMoney = todays.IsChecked == true;
            form.Slab = (string)slab.SelectedItem;
            var holdings = chosen.Where(c => c.Box.IsChecked == true).Select(c => c.Isin).ToList();
            if (form.Errors() is [var problem, ..])
            {
                _shell.Say(problem, InfoBarSeverity.Warning);
                return;
            }

            summary.Text = "Simulating…";
            result.Children.Clear();
            try
            {
                var made = await _shell.Api.HoldingsGoal(holdings, form.Request());
                Draw(result, Portfolios.Build(made));
                summary.Text = made.GoalOutcome is { ProbabilityOfTarget: { } chance } outcome
                    ? $"Chance of reaching the target: {outcome.Chance(chance)}"
                    : "Outcomes of the chosen holdings";
            }
            catch (ApiException)
            {
                summary.Text = "";
                throw;
            }
        }), accent: true);

        var column = Ui.Column(8, Ui.Heading("Against your goal", 20), Ui.Muted("Choose the holdings that count towards this goal."));
        foreach (var (_, box) in chosen)
        {
            column.Children.Add(box);
        }

        column.Children.Add(Ui.Row(8, goal, horizon, Ui.Written(target)));
        column.Children.Add(Ui.Row(8, Ui.Written(sip), stepUp, inflation));
        column.Children.Add(basis);
        column.Children.Add(todays);
        async void Suggest()
        {
            (form.Horizon, form.Inflation) = (horizon.Text, inflation.Text);
            try
            {
                var rates = await _shell.Api.Rates(form.RateYears);
                // The person may have typed a rate of their own while these loaded.
                if (form.Suggest(rates, inflation.Text))
                {
                    inflation.Text = form.Inflation;
                }

                basis.Text = ProfileForm.InflationBasis(rates);
            }
            catch (ApiException)
            {
                // The box keeps what it has.
                basis.Text = "";
            }
        }

        column.Loaded += (_, _) => Suggest();
        horizon.LostFocus += (_, _) => Suggest();
        column.Children.Add(slab);
        column.Children.Add(Ui.Muted("Results after tax and costs use the same assumptions as a new analysis."));
        column.Children.Add(test);
        column.Children.Add(summary);
        column.Children.Add(result);
        return column;
    }

    private StackPanel Commentary()
    {
        var shown = Ui.Column(8);
        var see = Ui.Button("See what would be sent", "PreviewAi", () => _shell.Do(async () =>
        {
            var preview = await _shell.Api.AiPreview();
            // Multiple lines must be allowed before the text is set, or only
            // the first line is kept: what is shown has to be all that is sent.
            var request = new TextBox
            {
                AcceptsReturn = true,
                IsReadOnly = true,
                TextWrapping = TextWrapping.Wrap,
                MaxHeight = 320,
            }.Id("AiRequest");
            request.Text = preview.Request;
            var send = Ui.Button("I agree: send exactly this", "SendAi", () => _shell.Do(async () =>
            {
                Draw(shown, new List<Block> { new Note("Waiting for the AI provider…") });
                try
                {
                    Draw(shown, Portfolios.Build(await _shell.Api.AiCommentary(preview.Id)));
                }
                catch (ApiException)
                {
                    shown.Children.Clear();
                    throw;
                }
            }), accent: true);
            shown.Children.Clear();
            shown.Children.Add(request);
            shown.Children.Add(send);
        }));
        return Ui.Column(8, Ui.Heading("AI description (optional)", 20), Ui.Muted(Portfolios.AskFirst), see, shown);
    }
}

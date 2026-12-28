using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

internal sealed partial class ProfilePage : UserControl
{
    private readonly IShell _shell;
    private readonly ProfileForm _form;
    private readonly TextBlock _errors = Ui.Text("").Id("FormErrors");
    private readonly Button _submit;
    private readonly List<Action> _typed = [];
    private readonly TextBlock _inflationHint = Ui.Muted("").Id("FutureAmount");
    private readonly TextBlock _targetNote = Ui.Text("").Id("TargetNote");
    private readonly TextBlock _inflationBasis = Ui.Muted(ProfileForm.InflationSource).Id("InflationBasis");
    private readonly TextBlock _rates = Ui.Muted("").Id("RatesNow");
    private readonly TextBlock _ratesError = Ui.Muted("").Id("RatesError");
    private double _ratesFor = -1;
    private TextBox _inflation = null!;
    private Expander _assumptions = null!;
    /// <summary>Each field's control and the line under it that says what is wrong with it.</summary>
    private readonly Dictionary<string, (Control Box, TextBlock Error)> _fields = [];
    private static string Kept => Path.Combine(AppData.Folder(), "last-form.json");

    public ProfilePage(IShell shell, ProfileForm? filled = null)
    {
        _shell = shell;
        _form = filled ?? ProfileForm.From(LastChoices());
        _errors.Foreground = Theme.Loss;
        _submit = Ui.Button("Start analysis", "Submit", Submit, accent: true);

        var instruments = Ui.Row(24);
        foreach (var option in ProfileForm.InstrumentOptions)
        {
            // No least width, so that the boxes are evenly spaced whatever their labels' length.
            var box = new CheckBox { Content = option, MinWidth = 0, IsChecked = _form.Instruments.Contains(option) }.Id("Instrument-" + option);
            box.Checked += (_, _) => Change(() => _form.Toggle(option, true));
            box.Unchecked += (_, _) => Change(() => _form.Toggle(option, false));
            instruments.Children.Add(box);
            if (option == ProfileForm.InstrumentOptions[0])
            {
                _fields["Instrument-Stocks"] = (box, Problem("Instrument-Stocks"));
            }
        }

        var single = Choice("Risk appetite", "Risk", ProfileForm.RiskOptions, _form.Risk, v => _form.Risk = v);
        var range = Ui.Row(
            12,
            Choice("From", "RiskFrom", ProfileForm.RiskOptions, _form.RiskFrom, v => _form.RiskFrom = v),
            Choice("To", "RiskTo", ProfileForm.RiskOptions, _form.RiskTo, v => _form.RiskTo = v));
        range.Visibility = Visibility.Collapsed;
        var useRange = new CheckBox { Content = "Allow a range of risk levels" }.Id("RiskRange");
        useRange.Checked += (_, _) => Change(() => Range(true));
        useRange.Unchecked += (_, _) => Change(() => Range(false));

        void Range(bool on)
        {
            _form.RiskIsRange = on;
            single.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
            range.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        }

        useRange.IsChecked = _form.RiskIsRange;
        var hint = Ui.Muted(_form.GoalHint);
        var goal = Choice(
            "Financial goal", "Goal", ProfileForm.GoalOptions.Select(g => g.Label).ToArray(),
            ProfileForm.GoalOptions.First(g => g.Value == _form.GoalType).Label,
            label =>
            {
                _form.GoalType = ProfileForm.GoalOptions.First(g => g.Label == label).Value;
                hint.Text = _form.GoalHint;
            });

        var todays = new CheckBox { Content = "My target is in today's rupees", IsChecked = _form.TargetInTodaysMoney }.Id("TodaysMoney");
        todays.Checked += (_, _) => Change(() => _form.TargetInTodaysMoney = true);
        todays.Unchecked += (_, _) => Change(() => _form.TargetInTodaysMoney = false);

        _fields["TodaysMoney"] = (todays, Problem("TodaysMoney"));

        var afterTax = new CheckBox { Content = "Also show results after tax and costs", IsChecked = _form.ShowAfterTax }.Id("AfterTax");
        var assumed = Ui.Column(
            8,
            Ui.Row(
                12,
                Choice("Your income tax slab (%)", "TaxSlab", ProfileForm.SlabOptions, _form.Slab, v => _form.Slab = v),
                Choice("Surcharge on your tax (%)", "Surcharge", ProfileForm.SurchargeOptions, _form.Surcharge, v => _form.Surcharge = v)),
            Ui.Row(
                12,
                Input("Exit load on equity funds sold within a year (%)", "ExitLoad", _form.ExitLoad, v => _form.ExitLoad = v),
                Input("Trading cost of each share or ETF trade (%)", "TradingCost", _form.TradingCost, v => _form.TradingCost = v)),
            Ui.Muted("The exit load and trading cost are assumptions: no free source lists them. Change them to match what you pay. Every tax rate and its source is listed with the results."));
        afterTax.Checked += (_, _) => Change(() => Taxed(true));
        afterTax.Unchecked += (_, _) => Change(() => Taxed(false));

        void Taxed(bool on)
        {
            _form.ShowAfterTax = on;
            assumed.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        }

        Taxed(_form.ShowAfterTax);

        var data = Ui.Muted("").Id("DataStatus");
        // Folded away with sensible values in place; the line on top says what they are.
        _assumptions = new Expander
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = Ui.Column(
                16,
                _inflation = Input("Inflation a year (%)", "Inflation", _form.Inflation, v => _form.Inflation = v),
                Under("Inflation"),
                _inflationBasis,
                RatesPanel(),
                afterTax,
                assumed),
        }.Id("Assumptions");
        var page = Ui.Page(Ui.Column(
            16,
            Ui.Heading("Your goal and limits", 28),
            Ui.Muted("These set which instruments are screened and how the illustrative portfolio is built."),
            Ui.TwoUp(
                Ui.Column(
                    12,
                    Ui.Heading("Your goal", 16),
                    // In pairs, so that the button to start is reached with less scrolling.
                    Ui.Row(12, goal, Ui.Column(4, Input("Time horizon (years)", "Horizon", _form.Horizon, v => _form.Horizon = v), Under("Horizon"))),
                    hint,
                    Ui.Row(
                        12,
                        Ui.Column(4, Input("Capital to deploy (₹, optional)", "Capital", _form.Capital, v => _form.Capital = v), Echo("Capital"), Under("Capital")),
                        Ui.Column(4, Input("Target amount (₹, optional)", "TargetAmount", _form.TargetAmount, v => _form.TargetAmount = v), Echo("TargetAmount"), Under("TargetAmount"))),
                    Ui.Muted("Target amount: the sum you need by the end of the horizon. Used to estimate your chance of getting there, and the monthly amount that reached it in the simulations."),
                    todays,
                    Under("TodaysMoney"),
                    _inflationHint,
                    _targetNote,
                    Ui.Row(
                        12,
                        Ui.Column(4, Input("Monthly investment (₹, optional)", "MonthlySip", _form.MonthlySip, v => _form.MonthlySip = v), Echo("MonthlySip"), Under("MonthlySip")),
                        Ui.Column(4, Input("Yearly step-up (%, optional)", "StepUp", _form.StepUp, v => _form.StepUp = v), Under("StepUp"))),
                    Ui.Muted("A monthly investment (SIP) is made at the start of each month; the step-up raises it once a year.")),
                Ui.Column(
                    12,
                    Ui.Heading("Your risk", 16),
                    single,
                    useRange,
                    range,
                    Under("RiskTo"),
                    Choice("Target return (CAGR %)", "TargetReturn", ProfileForm.ReturnOptions, _form.TargetReturn, v => _form.TargetReturn = v),
                    Ui.Heading("What to include", 16),
                    instruments,
                    Under("Instrument-Stocks"),
                    Ui.Muted("Gold is ticked because most goals hold some. Untick it to leave gold and silver out."))),
            _assumptions,
            data));
        // Below the form and outside its scrolling, so that it is always in view.
        var start = new Border
        {
            Padding = new Thickness(32, 8, 32, 8),
            Background = Theme.Page,
            BorderBrush = Theme.Line,
            BorderThickness = new Thickness(0, 1, 0, 0),
            Child = Ui.Column(
                4,
                _errors,
                Ui.Row(12, _submit, Ui.Muted("A run screens the market, backtests the picks and compiles the report, which takes a few minutes."))),
        };
        var whole = new Grid();
        whole.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        whole.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(start, 1);
        whole.Children.Add(page);
        whole.Children.Add(start);
        Content = whole;
        Head();
        Tidy();
        if (filled is not null)
        {
            Change(() => { });
        }

        Loaded += (_, _) =>
        {
            ShowData(data);
            LoadRates();
        };
    }

    /// <summary>The folded section's heading, which says what is assumed. A screen reader is given
    /// the same words: the control does not keep its own name in step with a changed heading.</summary>
    private void Head()
    {
        var line = "Assumptions: " + _form.AssumptionsLine;
        _assumptions.Header = line;
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_assumptions, line);
    }

    private void Tidy()
    {
        foreach (var line in new[] { _errors, _inflationHint, _targetNote })
        {
            line.Visibility = line.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }
    }

    private async void ShowData(TextBlock data)
    {
        // The engine may still be starting; this line is only for information.
        for (var attempt = 0; attempt < 600 && IsLoaded; attempt++)
        {
            try
            {
                var info = await _shell.Api.Ingestion();
                if (info.Run is not { Status: "running" } run)
                {
                    data.Text = info.Schemes > 0
                        ? ""
                        : "Mutual fund prices have not been downloaded yet; a run started now will not include funds.";
                    return;
                }

                data.Text = $"Downloading mutual fund prices: {run.Succeeded + run.Failed} of {run.Total}. A run started now may miss some funds.";
            }
            catch (ApiException)
            {
            }

            await Task.Delay(2000);
        }
    }

    private void Change(Action change)
    {
        change();
        var errors = _form.Errors();
        _errors.Text = string.Join("\n", errors);
        _inflationHint.Text = _form.InflationHint;
        _targetNote.Text = _form.TargetNote;
        var problems = _form.Problems();
        foreach (var (field, (_, line)) in _fields)
        {
            line.Text = string.Join("\n", problems.Where(p => p.Field == field).Select(p => p.Message));
            line.Visibility = line.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }

        if (_assumptions is not null)
        {
            Head();
        }

        Tidy();
        if (IsLoaded && _form.RateYears != _ratesFor)
        {
            LoadRates();
        }
    }

    private Expander RatesPanel()
    {
        var boxes = ProfileForm.RateKinds
            .Select(k => (k.Kind, Box: new TextBox { Header = k.Label, MinWidth = 180 }.Id($"Rate_{k.Kind}")))
            .ToList();
        var use = new Button { Content = "Use these values" }.Id("UseRates");
        use.Click += async (_, _) =>
        {
            var (changes, error) = ProfileForm.RateChanges(boxes.Select(b => (b.Kind, b.Box.Text)).ToList());
            _ratesError.Text = error;
            if (changes.Count > 0 && await SendRates(changes))
            {
                boxes.ForEach(b => b.Box.Text = "");
            }
        };
        var back = new Button { Content = "Use the figures that came with the app" }.Id("ShippedRates");
        back.Click += async (_, _) =>
            await SendRates(ProfileForm.RateKinds.Select(k => new RateChange(k.Kind, null)).ToList());
        return new Expander
        {
            Header = "Today's interest and inflation rates",
            HorizontalAlignment = HorizontalAlignment.Stretch,
            Content = Ui.Column(
                8,
                _rates,
                Ui.Muted(ProfileForm.RatesNote),
                Ui.Row(12, [.. boxes.Select(b => (FrameworkElement)b.Box)]),
                Ui.Row(12, use, back),
                _ratesError),
        }.Id("Rates");
    }

    private async Task<bool> SendRates(IReadOnlyList<RateChange> changes)
    {
        try
        {
            await _shell.Api.ChangeRates(changes);
        }
        catch (ApiException error)
        {
            _ratesError.Text = error.Message;
            return false;
        }

        _ratesError.Text = "";
        LoadRates();
        return true;
    }

    private async void LoadRates()
    {
        var years = _ratesFor = _form.RateYears;
        // The engine may still be starting.
        for (var attempt = 0; attempt < 600 && years == _ratesFor; attempt++)
        {
            try
            {
                var rates = await _shell.Api.Rates(years);
                if (years != _ratesFor)
                {
                    return;
                }

                _rates.Text = ProfileForm.RateLines(rates);
                _inflationBasis.Text = ProfileForm.InflationBasis(rates);
                if (_form.Suggest(rates))
                {
                    _inflation.Text = _form.Inflation;
                }

                // Said here, not left to the box's own event: a box in a folded section raises none.
                Change(() => { });

                return;
            }
            catch (ApiException)
            {
            }

            await Task.Delay(2000);
        }
    }

    // Keeping the choices is a convenience: a file that cannot be read or written
    // must not stop the form from opening, or a started run from being shown.
    private static string? LastChoices()
    {
        try
        {
            return File.Exists(Kept) ? File.ReadAllText(Kept) : null;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            return null;
        }
    }

    private void Keep()
    {
        try
        {
            File.WriteAllText(Kept, _form.Kept());
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException)
        {
            // The next analysis then starts from a fresh form.
        }
    }

    private static TextBlock Problem(string field)
    {
        var line = Ui.Text("").Id("Error-" + field);
        line.Foreground = Theme.Loss;
        line.Visibility = Visibility.Collapsed;
        return line;
    }

    /// <summary>The line for a field's mistakes, to be placed under it.</summary>
    private TextBlock Under(string field) => _fields[field].Error;

    private ComboBox Choice(string header, string id, IReadOnlyList<string> options, string selected, Action<string> set)
    {
        var box = new ComboBox { Header = header, MinWidth = 260 }.Id(id);
        foreach (var option in options)
        {
            box.Items.Add(option);
        }

        box.SelectedItem = selected;
        box.SelectionChanged += (_, _) => Change(() => set((string)box.SelectedItem));
        _fields[id] = (box, Problem(id));
        return box;
    }

    /// <summary>The amount in a box, written out under it as it is typed.</summary>
    private TextBlock Echo(string field)
    {
        var box = (TextBox)_fields[field].Box;
        var line = Ui.Muted("").Id("Echo-" + field);
        void Write()
        {
            line.Text = ProfileForm.Echo(box.Text);
            line.Visibility = line.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        }

        box.TextChanged += (_, _) => Write();
        Write();
        return line;
    }

    private TextBox Input(string header, string id, string value, Action<string> set)
    {
        var box = new TextBox { Header = header, Text = value, Width = 260, HorizontalAlignment = HorizontalAlignment.Left }.Id(id);
        box.TextChanged += (_, _) => Change(() => set(box.Text));
        _typed.Add(() => set(box.Text));
        _fields[id] = (box, Problem(id));
        return box;
    }

    private void Submit()
    {
        // TextChanged is raised late, so the last thing typed may not have arrived yet.
        Change(() => _typed.ForEach(read => read()));
        if (_form.Problems() is [var first, ..])
        {
            // To the first thing to put right, opening the fold that hides it.
            if (first.Field is "Inflation" or "ExitLoad" or "TradingCost")
            {
                _assumptions.IsExpanded = true;
                _assumptions.UpdateLayout();
            }

            _fields[first.Field].Box.Focus(FocusState.Programmatic);
            return;
        }

        _submit.IsEnabled = false;
        _shell.Do(async () =>
        {
            try
            {
                var request = _form.Request();
                var id = await _shell.Api.CreateSession(request);
                await _shell.Api.Run(id);
                Keep();
                _shell.Go(new RunPage(_shell, id, request));
            }
            finally
            {
                _submit.IsEnabled = true;
            }
        });
    }
}

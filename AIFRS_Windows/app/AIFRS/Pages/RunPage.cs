using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

internal sealed partial class RunPage : UserControl
{
    private readonly IShell _shell;
    private readonly string _id;
    private readonly CancellationTokenSource _left = new();
    private readonly List<(TextBlock State, ProgressRing Ring, FontIcon Mark)> _cards = [];
    private readonly StackPanel _end = Ui.Column(8);
    private readonly TextBlock _title = Ui.Heading("Analysis in progress", 28).Id("RunTitle");
    private readonly NewSession? _request;
    private readonly TextBlock _where = Ui.Text("").Id("RunProgress");
    private readonly DispatcherTimer _clock = new() { Interval = TimeSpan.FromSeconds(1) };
    private readonly Button _cancel;
    private IReadOnlyList<StepState> _states = Agents.States(null);
    private readonly TextBlock _expect;
    private DateTimeOffset _since = DateTimeOffset.UtcNow;

    /// <param name="request">What was asked for, where this screen's run was started from the form:
    /// it can then be sent again as it is.</param>
    public RunPage(IShell shell, string id, NewSession? request = null)
    {
        _request = request;
        _shell = shell;
        _id = id;
        var cards = Ui.Column(12);
        foreach (var agent in Agents.All)
        {
            var state = Ui.Text("Waiting").Id("State-" + agent.Step);
            var ring = new ProgressRing { IsActive = false, Width = 24, Height = 24 };
            // Always the same size, so the names line up whatever the state.
            var mark = new FontIcon { FontSize = 20, Width = 24 };
            var both = new Grid { Width = 24, Height = 24 };
            both.Children.Add(mark);
            both.Children.Add(ring);
            _cards.Add((state, ring, mark));
            cards.Children.Add(Ui.Card(Ui.Column(
                4,
                Ui.Row(12, both, Ui.Heading($"{agent.Name} · {agent.Role}", 16)),
                Ui.Muted(agent.Description),
                state)));
        }

        // What stops a run is said above the steps, in view in a small window.
        _cancel = Ui.Button("Cancel", "CancelRun", () => _shell.Do(Cancel));
        _expect = Ui.Muted(Agents.Expect);
        Content = Ui.Page(Ui.Column(16, _title, _where, _end, _expect, Ui.Row(8, _cancel), cards));
        Show(null);
        _clock.Tick += (_, _) => _where.Text = Agents.Where(_states, DateTimeOffset.UtcNow - _since);
        Loaded += (_, _) =>
        {
            _clock.Start();
            _shell.Do(Follow);
            _shell.Do(Started);
        };
        Unloaded += (_, _) =>
        {
            _clock.Stop();
            _left.Cancel();
        };
    }

    /// <summary>The time counts from when the analysis was asked for, also on coming back to it.</summary>
    private async Task Started() => _since = (await _shell.Api.Session(_id)).CreatedAt;

    private async Task Cancel()
    {
        _cancel.IsEnabled = false;
        try
        {
            await _shell.Api.Cancel(_id);
        }
        catch (ApiException)
        {
            // It ended just as the button was pressed, or the engine could not be told: ask again.
            _cancel.IsEnabled = true;
            throw;
        }
    }

    private void Show(Progress? progress)
    {
        var states = _states = Agents.States(progress);
        _where.Text = Agents.Where(states, DateTimeOffset.UtcNow - _since);
        for (var i = 0; i < _cards.Count; i++)
        {
            _cards[i].Ring.IsActive = states[i] == StepState.Active;
            var mark = _cards[i].Mark;
            mark.Visibility = states[i] == StepState.Active ? Visibility.Collapsed : Visibility.Visible;
            // A ring while waiting, a tick when done, a cross where it stopped.
            (mark.Glyph, mark.Foreground) = states[i] switch
            {
                StepState.Done => ("\uE73E", Theme.Gain),
                StepState.Error => ("\uEA39", Theme.Loss),
                _ => ("\uEA3A", Theme.Muted),
            };
            _cards[i].State.Text = states[i] switch
            {
                StepState.Active => "Working",
                StepState.Done => "Done",
                StepState.Error => "Stopped here",
                _ => "Waiting",
            };
        }
    }

    private async Task Follow()
    {
        try
        {
            await foreach (var progress in Follower.Follow(
                () => _shell.Api, _id, TimeSpan.FromSeconds(3), TimeSpan.FromMinutes(20),
                () => _shell.EngineGone, _left.Token))
            {
                Show(progress);
                if (progress.SessionStatus is "failed" or Follower.Lost)
                {
                    _clock.Stop();
                    // A run that has ended, or cannot be seen, has no time "so far".
                    _where.Visibility = _expect.Visibility = Visibility.Collapsed;
                    _cancel.Visibility = Visibility.Collapsed;
                }
                if (progress.SessionStatus == "completed")
                {
                    _shell.Go(new ResultsPage(_shell, _id));
                }
                else if (progress.SessionStatus == "failed")
                {
                    var why = progress.ErrorMessage ?? "The analysis could not be completed.";
                    _title.Text = "Analysis stopped";
                    var retry = _request is not null && Failures.Retryable(why);
                    var adjust = Ui.Button(
                        "Adjust your profile", "Adjust", () => _shell.Go(new ProfilePage(_shell)), accent: !retry);
                    Button? again = null;
                    if (retry)
                    {
                        again = Ui.Button("Try again", "TryAgain", () => _shell.Do(() => Again(_request!, again!, adjust)), accent: true);
                    }

                    Stopped(
                        "The analysis stopped", why, Failures.NextStep(why),
                        again is null ? adjust : Ui.Row(8, again, adjust));
                }
                else if (progress.SessionStatus == Follower.Lost)
                {
                    Stopped(
                        "Lost touch with the analysis", progress.ErrorMessage!, "The run may still finish.",
                        Ui.Button("Check again", "CheckAgain", () => _shell.Go(new RunPage(_shell, _id)), accent: true));
                }
            }
        }
        catch (OperationCanceledException)
        {
            // The person went to another screen; the run carries on.
        }
    }

    private async Task Again(NewSession request, params Button[] buttons)
    {
        // Until it is sent, a second press must not start a second analysis, nor leave this screen.
        foreach (var button in buttons)
        {
            button.IsEnabled = false;
        }

        try
        {
            var id = await _shell.Api.CreateSession(request);
            await _shell.Api.Run(id);
            _shell.Go(new RunPage(_shell, id, request));
        }
        finally
        {
            foreach (var button in buttons)
            {
                button.IsEnabled = true;
            }
        }
    }

    /// <summary>Why the run stopped and what to do, where it cannot be missed.</summary>
    private void Stopped(string heading, string why, string next, FrameworkElement action)
    {
        // A red cross only for a run that did stop.
        var failed = heading == "The analysis stopped";
        var title = Ui.Row(
            8,
            new FontIcon { Glyph = failed ? "\uEA39" : "\uE7BA", Foreground = failed ? Theme.Loss : Theme.Muted, FontSize = 18 },
            Ui.Heading(heading, 16).Id("RunHeading"));
        var card = Ui.Card(Ui.Column(8, title, Ui.Text(why).Id("RunError"), Ui.Text(next).Id("RunNext"), action));
        card.BorderBrush = failed ? Theme.Loss : Theme.Line;
        _end.Children.Clear();
        _end.Children.Add(card);
    }
}

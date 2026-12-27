using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

internal sealed partial class RunPage : UserControl
{
    private readonly IShell _shell;
    private readonly string _id;
    private readonly CancellationTokenSource _left = new();
    private readonly List<(TextBlock State, ProgressRing Ring)> _cards = [];
    private readonly StackPanel _end = Ui.Column(8);

    public RunPage(IShell shell, string id)
    {
        _shell = shell;
        _id = id;
        var cards = Ui.Column(12);
        foreach (var agent in Agents.All)
        {
            var state = Ui.Text("Waiting").Id("State-" + agent.Step);
            var ring = new ProgressRing { IsActive = false, Width = 24, Height = 24 };
            _cards.Add((state, ring));
            cards.Children.Add(Ui.Card(Ui.Column(
                4,
                Ui.Row(12, ring, Ui.Heading($"{agent.Name} · {agent.Role}", 16)),
                Ui.Muted(agent.Description),
                state)));
        }

        Content = Ui.Page(Ui.Column(16, Ui.Heading("Analysis in progress", 28), cards, _end));
        Show(null);
        Loaded += (_, _) => _shell.Do(Follow);
        Unloaded += (_, _) => _left.Cancel();
    }

    private void Show(Progress? progress)
    {
        var states = Agents.States(progress);
        for (var i = 0; i < _cards.Count; i++)
        {
            _cards[i].Ring.IsActive = states[i] == StepState.Active;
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
                if (progress.SessionStatus == "completed")
                {
                    _shell.Go(new ResultsPage(_shell, _id));
                }
                else if (progress.SessionStatus == "failed")
                {
                    _end.Children.Clear();
                    _end.Children.Add(Ui.Text(progress.ErrorMessage ?? "The analysis could not be completed.").Id("RunError"));
                    _end.Children.Add(Ui.Button("Adjust your profile and try again", "TryAgain", () => _shell.Go(new ProfilePage(_shell))));
                }
                else if (progress.SessionStatus == Follower.Lost)
                {
                    _end.Children.Clear();
                    _end.Children.Add(Ui.Text(progress.ErrorMessage!));
                    _end.Children.Add(Ui.Button("Check again", "CheckAgain", () => _shell.Go(new RunPage(_shell, _id))));
                }
            }
        }
        catch (OperationCanceledException)
        {
            // The person went to another screen; the run carries on.
        }
    }
}

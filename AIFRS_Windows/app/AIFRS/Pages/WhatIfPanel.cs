using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

/// <summary>Sliders that answer "what if?" from a finished analysis.</summary>
internal static class WhatIfPanel
{
    /// <summary>How long a slider must rest before it is asked about.</summary>
    private static readonly TimeSpan Settle = TimeSpan.FromMilliseconds(120);

    public static async Task Fill(StackPanel panel, IShell shell, string id)
    {
        WhatIfModel model;
        try
        {
            model = new WhatIfModel(await shell.Api.WhatIfStart(id));
        }
        catch (ApiException error)
        {
            panel.Children.Add(Ui.Muted(error.Message));
            return;
        }

        var answer = Ui.Column(8);
        var summary = Ui.Text("").Id("WhatIfSummary");
        AutomationProperties.SetLiveSetting(summary, AutomationLiveSetting.Polite);

        var sameMix = Ui.Muted("").Id("WhatIfSameMix");

        async Task Ask()
        {
            var question = model.Ask();
            await Task.Delay(Settle);
            if (!model.IsLatest(question))
            {
                return;
            }

            try
            {
                var found = await shell.Api.WhatIf(id, model.Values);
                if (model.IsLatest(question))
                {
                    summary.Text = Results.WhatIfSummary(found);
                    sameMix.Text = model.SameMix(found) ?? "";
                    FrameworkElementAutomationPeer.FromElement(summary)?
                        .RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
                    answer.Children.Clear();
                    foreach (var block in Results.WhatIf(found))
                    {
                        answer.Children.Add(BlockView.Draw(block));
                    }
                }
            }
            catch (ApiException error) when (model.IsLatest(question))
            {
                answer.Children.Clear();
                summary.Text = error.Message;
            }
            catch (ApiException)
            {
            }
        }

        panel.Children.Add(Ui.Heading("What if?", 20));
        panel.Children.Add(Ui.Muted("Same holdings and simulated futures, with other values. Nothing above changes."));
        foreach (var item in model.Sliders)
        {
            var slider = new Slider
            {
                Minimum = item.Lowest,
                Maximum = item.Highest,
                Value = 0,
                StepFrequency = 1,
                SmallChange = 1,
                Header = item.Header,
                IsThumbToolTipEnabled = false,
                MaxWidth = 520,
                HorizontalAlignment = HorizontalAlignment.Left,
                Width = 520,
                IsEnabled = item != model.Risk || model.RiskUnavailable is null,
            }.Id(item.Id);
            AutomationProperties.SetName(slider, item.Header);
            slider.ValueChanged += (_, change) =>
            {
                item.Position = (int)Math.Round(change.NewValue);
                slider.Header = item.Header;
                AutomationProperties.SetName(slider, item.Header);
                _ = Ask();
            };
            panel.Children.Add(slider);
        }

        panel.Children.Add(sameMix);
        if (model.RiskUnavailable is { } why)
        {
            panel.Children.Add(Ui.Muted(why));
        }

        panel.Children.Add(summary);
        panel.Children.Add(answer);
        panel.Children.Add(Ui.Button(
            "Run a full analysis with these values", "WhatIfFull", () => shell.Go(new ProfilePage(shell, model.Form()))));
        await Ask();
    }
}

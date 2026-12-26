using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS;

/// <summary>What a page needs from the window.</summary>
internal interface IShell
{
    ApiClient Api { get; }

    /// <summary>Why the engine will not run again, or null while it runs or is being started.</summary>
    string? EngineGone { get; }

    Window Window { get; }

    XamlRoot Root { get; }

    void Go(UIElement page);

    void Say(string message, InfoBarSeverity severity);
}

internal static class ShellActions
{
    /// <summary>Runs a request from a button or a page; a failure is shown, not thrown.</summary>
    public static async void Do(this IShell shell, Func<Task> work)
    {
        try
        {
            await work();
        }
        catch (Exception error)
        {
            shell.Say(Failures.Describe(error), InfoBarSeverity.Error);
        }
    }

    /// <summary>Fills a page. If that fails the page says why and offers to try again.</summary>
    public static async void Load(this IShell shell, UserControl page, string waiting, Func<Task> load)
    {
        page.Content = Ui.Page(Ui.Text(waiting));
        try
        {
            await load();
        }
        catch (Exception error)
        {
            page.Content = Ui.Page(Ui.Column(
                12,
                Ui.Text(Failures.Describe(error)).Id("LoadError"),
                Ui.Button("Try again", "TryLoadAgain", () => shell.Load(page, waiting, load))));
        }
    }

    public static async Task<bool> Confirm(this IShell shell, string title, string message, string yes)
    {
        var dialog = new ContentDialog
        {
            XamlRoot = shell.Root,
            Title = title,
            Content = Ui.Text(message),
            PrimaryButtonText = yes,
            CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Close,
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }
}

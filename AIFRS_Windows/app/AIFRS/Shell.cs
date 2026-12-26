using AIFRS.Core;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS;

/// <summary>What a page needs from the window.</summary>
internal interface IShell
{
    ApiClient Api { get; }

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
            shell.Say(
                error is ApiException ? error.Message : $"Something went wrong: {error.Message}",
                InfoBarSeverity.Error);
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

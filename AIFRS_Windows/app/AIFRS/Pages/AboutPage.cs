using AIFRS.Core;
using Microsoft.UI.Xaml.Controls;

namespace AIFRS.Pages;

internal sealed partial class AboutPage : UserControl
{
    public AboutPage()
    {
        var version = typeof(AboutPage).Assembly.GetName().Version?.ToString(3);
        Content = Ui.Page(Ui.Column(
            16,
            Ui.Heading("About AIFRS", 28),
            Ui.Text($"Version {version}. Free and open source under the Apache License 2.0. Copyright FinAgents India contributors."),
            Ui.Text("No accounts, telemetry, advertising or paid features. Your runs stay on this PC."),
            Ui.Heading("Disclaimer", 18),
            Ui.Card(Ui.Text(Legal.Disclaimer).Id("FullDisclaimer")),
            Ui.Heading("Licences", 18),
            Ui.Text($"LICENSE, NOTICE and THIRD-PARTY-NOTICES.txt are in {AppContext.BaseDirectory}"),
            Ui.Heading("Data", 18),
            Ui.Text("Prices come from Yahoo Finance, NSE, AMFI and mfapi.in, fetched by your PC for your own use. These sources can be wrong, late or unavailable, and their terms apply. AIFRS is not affiliated with or endorsed by any of them.")));
    }
}

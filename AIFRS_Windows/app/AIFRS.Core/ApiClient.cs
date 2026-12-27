using System.Net.Http.Json;
using System.Runtime.CompilerServices;
using System.Text.Json;

namespace AIFRS.Core;

/// <summary>A request the backend turned down, or could not answer.</summary>
public sealed class ApiException(string message, int? status = null) : Exception(message)
{
    /// <summary>The HTTP status, if the engine answered at all.</summary>
    public int? Status => status;
}

/// <summary>The backend's routes. The client already carries the address and token.</summary>
public sealed class ApiClient
{
    private readonly HttpClient _http;

    public ApiClient(HttpClient http, string userId)
    {
        _http = http;
        http.DefaultRequestHeaders.Remove("X-User-Id");
        http.DefaultRequestHeaders.Add("X-User-Id", userId);
    }

    public async Task<string> CreateSession(NewSession request) =>
        (await Send<JsonElement>(HttpMethod.Post, "api/sessions", request)).GetProperty("id").GetString()!;

    public Task Run(string id) => Send<JsonElement>(HttpMethod.Post, $"api/sessions/{id}/run", new { });

    /// <summary>Stops a run under way.</summary>
    public Task Cancel(string id) => Send<JsonElement>(HttpMethod.Post, $"api/sessions/{id}/cancel", new { });

    public Task<List<SessionSummary>> Sessions() => Send<List<SessionSummary>>(HttpMethod.Get, "api/sessions");

    public Task<SessionDetail> Session(string id) => Send<SessionDetail>(HttpMethod.Get, $"api/sessions/{id}");

    public Task<Dictionary<string, List<PricePoint>>> PriceHistory(string id) =>
        Send<Dictionary<string, List<PricePoint>>>(HttpMethod.Get, $"api/sessions/{id}/price-history");

    public Task<WhatIfStart> WhatIfStart(string id) => Send<WhatIfStart>(HttpMethod.Get, $"api/sessions/{id}/what-if");

    public Task<WhatIfAnswer> WhatIf(string id, WhatIfValues values) =>
        Send<WhatIfAnswer>(HttpMethod.Post, $"api/sessions/{id}/what-if", values);

    public Task<PlanList> Plans() => Send<PlanList>(HttpMethod.Get, "api/plans");

    public async Task<string> SavePlan(string session, string name) =>
        (await Send<JsonElement>(HttpMethod.Post, "api/plans", new { session_id = session, name })).GetProperty("id").GetString()!;

    public Task<Plan> Plan(string id) => Send<Plan>(HttpMethod.Get, $"api/plans/{id}");

    public Task DeletePlan(string id) => Send<JsonElement>(HttpMethod.Delete, $"api/plans/{id}");

    /// <summary>Adds an entry, or corrects the one given.</summary>
    public Task<Plan> PutEntry(string plan, long? entry, EntryValues values) => entry is { } id
        ? Send<Plan>(HttpMethod.Put, $"api/plans/{plan}/entries/{id}", values)
        : Send<Plan>(HttpMethod.Post, $"api/plans/{plan}/entries", values);

    public Task<Plan> DeleteEntry(string plan, long entry) =>
        Send<Plan>(HttpMethod.Delete, $"api/plans/{plan}/entries/{entry}");

    public Task SetReminders(bool on) => Send<JsonElement>(HttpMethod.Put, "api/plan-reminders", new { on });

    public Task<Statement> ReadStatement(string path, string password) =>
        Send<Statement>(HttpMethod.Post, "api/portfolio/read", new { path, password });

    public Task<FundHouses> FundHouses() => Send<FundHouses>(HttpMethod.Get, "api/holdings");

    /// <summary>Says what a holdings file holds; keeps it only when <paramref name="use"/> is set.</summary>
    public Task<OpenedFile> OpenHoldings(string path, string? session, bool use) =>
        Send<OpenedFile>(HttpMethod.Post, "api/holdings/file", new { path, session_id = session, use });

    public Task RemoveHoldings(string name) =>
        Send<JsonElement>(HttpMethod.Post, "api/holdings/remove", new { name });

    public Task<Held> Portfolio() => Send<Held>(HttpMethod.Get, "api/portfolio");

    public Task<Held> ImportStatement(Statement statement) => Send<Held>(HttpMethod.Post, "api/portfolio", statement);

    public Task<Held> CorrectPortfolio(IReadOnlyList<Holding> holdings) =>
        Send<Held>(HttpMethod.Put, "api/portfolio", new { holdings });

    public Task DeletePortfolio() => Send<JsonElement>(HttpMethod.Delete, "api/portfolio");

    public Task<HoldingsReport> HoldingsReport() =>
        Send<HoldingsReport>(HttpMethod.Post, "api/portfolio/report", new { });

    public Task<HoldingsGoal> HoldingsGoal(IReadOnlyList<string> holdings, NewSession goal) =>
        Send<HoldingsGoal>(HttpMethod.Post, "api/portfolio/goal", new { holdings, goal });

    public Task<AiPreview> AiPreview() => Send<AiPreview>(HttpMethod.Post, "api/portfolio/commentary/preview", new { });

    public Task<AiCommentary> AiCommentary(string id) =>
        Send<AiCommentary>(HttpMethod.Post, "api/portfolio/commentary", new { id });

    public Task<SettingsInfo> Settings() => Send<SettingsInfo>(HttpMethod.Get, "api/settings");

    /// <param name="provider">The provider for reports, empty for none, or null to leave it.</param>
    public Task<SettingsInfo> ChangeSettings(string? provider, ProviderUpdate? update = null) =>
        Send<SettingsInfo>(HttpMethod.Put, "api/settings", new { provider, update });

    public Task<TestResult> TestProvider(string id) => Send<TestResult>(HttpMethod.Post, "api/settings/test", new { id });

    public async Task<List<string>> Models(string id) =>
        (await Send<Dictionary<string, List<string>>>(HttpMethod.Get, $"api/settings/models?id={id}"))["models"];

    public async Task<string> ConnectOpenRouter() =>
        (await Send<Dictionary<string, string>>(HttpMethod.Post, "api/connect/openrouter", new { }))["url"];

    public Task<ConnectStatus> ConnectStatus() => Send<ConnectStatus>(HttpMethod.Get, "api/connect/openrouter");

    public Task<RatesNow> Rates(double years) => Send<RatesNow>(
        HttpMethod.Get, $"api/rates?years={years.ToString(System.Globalization.CultureInfo.InvariantCulture)}");

    public Task<RatesNow> ChangeRates(IReadOnlyList<RateChange> changes) =>
        Send<RatesNow>(HttpMethod.Put, "api/rates", new { changes });

    public Task<IngestionInfo> Ingestion() => Send<IngestionInfo>(HttpMethod.Get, "api/ingestion");

    public Task StartIngestion() => Send<JsonElement>(HttpMethod.Post, "api/ingestion", new { });

    /// <summary>The run's progress, one item each time it changes, until it ends.</summary>
    public async IAsyncEnumerable<Progress> Watch(string id, [EnumeratorCancellation] CancellationToken cancel = default)
    {
        using var response = await _http.GetAsync(
            $"api/sessions/{id}/stream", HttpCompletionOption.ResponseHeadersRead, cancel);
        await Check(response);
        using var reader = new StreamReader(await response.Content.ReadAsStreamAsync(cancel));
        while (await reader.ReadLineAsync(cancel) is { } line)
        {
            if (line.StartsWith("data: ", StringComparison.Ordinal))
            {
                yield return JsonSerializer.Deserialize<Progress>(line[6..], Json.Options)!;
            }
        }
    }

    private async Task<T> Send<T>(HttpMethod method, string path, object? body = null)
    {
        try
        {
            using var request = new HttpRequestMessage(method, path);
            if (body is not null)
            {
                request.Content = JsonContent.Create(body, body.GetType(), options: Json.Options);
            }

            using var response = await _http.SendAsync(request);
            await Check(response);
            return response.StatusCode == System.Net.HttpStatusCode.NoContent
                ? default!
                : (await response.Content.ReadFromJsonAsync<T>(Json.Options))!;
        }
        catch (Exception error) when (error is HttpRequestException or TaskCanceledException or JsonException
            or ObjectDisposedException)
        {
            throw new ApiException("The analysis engine did not answer. Restart AIFRS and try again.");
        }
    }

    private static async Task Check(HttpResponseMessage response)
    {
        if (response.IsSuccessStatusCode)
        {
            return;
        }

        string? detail = null;
        try
        {
            detail = (await response.Content.ReadFromJsonAsync<Dictionary<string, string>>())?["detail"];
        }
        catch (Exception error) when (error is JsonException or KeyNotFoundException)
        {
        }

        throw new ApiException(detail ?? $"The request failed ({(int)response.StatusCode}).", (int)response.StatusCode);
    }
}

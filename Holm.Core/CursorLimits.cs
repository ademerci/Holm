using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch;

/// <summary>
/// Cursor's included usage, the numbers its dashboard shows. Cursor keeps its sign-in in the editor's own SQLite store
/// (<c>User/globalStorage/state.vscdb</c>, key <c>cursorAuth/accessToken</c>). These endpoints are the ones the
/// dashboard and other usage monitors call; Cursor doesn't document them, so every field is read defensively.
/// <list type="bullet">
/// <item>the sign-in is only read, never written, logged or sent anywhere but Cursor;</item>
/// <item>an expired sign-in (the JWT's <c>exp</c>) is never sent; the last reading stays, marked old;</item>
/// <item>at most one request every five minutes; 429 backs off 60 s × 2ⁿ up to 15 minutes;</item>
/// <item>the current period first (it knows the weekly windows of newer plans), the monthly summary as a fallback.</item>
/// </list>
/// </summary>
internal sealed class CursorLimits
{
    const string PeriodEndpoint = "https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage";
    const string SummaryEndpoint = "https://cursor.com/api/usage-summary";
    const string TokenKey = "cursorAuth/accessToken";
    const int MaxResponseBytes = 256 * 1024;
    internal static readonly TimeSpan Floor = TimeSpan.FromMinutes(5);
    static readonly TimeSpan MaxBackoff = TimeSpan.FromMinutes(15);

    static readonly HttpClient Http = CreateHttpClient();

    static HttpClient CreateHttpClient()
    {
        var handler = SecurityGuards.CreateSafeHttpHandler(allowRedirects: false);
        handler.PooledConnectionLifetime = TimeSpan.FromMinutes(10);
        return new HttpClient(handler)
        {
            Timeout = TimeSpan.FromSeconds(15),
            DefaultRequestHeaders = { UserAgent = { new ProductInfoHeaderValue("Holm", typeof(CursorLimits).Assembly.GetName().Version?.ToString(3) ?? "1") } },
        };
    }

    readonly string _stateDb, _cliConfig;
    readonly Func<byte[], byte[]>? _dpapiUnprotect;
    DateTime _lastAttempt = DateTime.MinValue, _waitUntil = DateTime.MinValue;
    int _rateLimited;

    /// <param name="stateDb">Cursor's <c>state.vscdb</c>.</param>
    /// <param name="cliConfig">The Cursor CLI's <c>~/.cursor/cli-config.json</c>, which names the account.</param>
    /// <param name="dpapiUnprotect">
    /// Windows: DPAPI for the current user, to open the sign-in newer Cursor versions keep encrypted at rest. Null elsewhere.
    /// </param>
    public CursorLimits(string stateDb, string cliConfig, Func<byte[], byte[]>? dpapiUnprotect = null)
        => (_stateDb, _cliConfig, _dpapiUnprotect) = (stateDb, cliConfig, dpapiUnprotect);

    /// <summary>Where Cursor keeps its state on this OS.</summary>
    public static string DefaultStateDb(string home, string appData)
    {
        string config = OperatingSystem.IsWindows() ? appData
            : Environment.GetEnvironmentVariable("XDG_CONFIG_HOME") is { Length: > 0 } xdg && Path.IsPathFullyQualified(xdg) ? xdg
            : Path.Combine(home, ".config");
        return Path.Combine(config, "Cursor", "User", "globalStorage", "state.vscdb");
    }

    /// <summary>True when Cursor's state exists on this PC at all: no file, no Cursor section.</summary>
    public bool IsInstalled => File.Exists(_stateDb);
    public IReadOnlyList<AiUsageLimit> Limits { get; private set; } = Array.Empty<AiUsageLimit>();
    public DateTime? FetchedAt { get; private set; }
    public string? Problem { get; private set; }
    public bool IsStale(DateTime nowUtc) => FetchedAt is { } at && (nowUtc - at > Floor + Floor || Limits.Any(l => l.ResetsAt <= nowUtc));

    public async Task RefreshAsync(DateTime nowUtc, CancellationToken cancel = default)
    {
        if (nowUtc - _lastAttempt < Floor || nowUtc < _waitUntil) return;
        _lastAttempt = nowUtc;
        if (!IsInstalled) { Problem = null; return; }
        if (SqliteValue.Read(_stateDb, "ItemTable", "key", "value", TokenKey) is not { Length: > 20 } stored)
        {
            Problem = "Not signed in to Cursor";
            return;
        }
        // Newer versions keep it sealed with Electron's safeStorage, next to Cursor's "Local State".
        string userData = Path.GetDirectoryName(Path.GetDirectoryName(Path.GetDirectoryName(Path.GetFullPath(_stateDb)))) ?? "";
        var (opened, raw) = ElectronSafeStorage.Open(stored, userData, _dpapiUnprotect);
        if (opened == ElectronSafeStorage.Result.KeyringUnsupported) { Problem = "Cursor keeps its sign-in in the system keyring · not readable yet"; return; }
        if (raw is null || Clean(raw) is not { } token)
        {
            Problem = opened == ElectronSafeStorage.Result.Failed ? "Couldn't open Cursor's stored sign-in" : "Not signed in to Cursor";
            return;
        }
        var claims = Claims(token);
        if (claims.ExpiresAt is { } exp && exp <= nowUtc.AddMinutes(1)) { Problem = "Sign-in expired · open Cursor once to renew it"; return; }

        var (status, body, retryAfter) = await SendAsync(Period(token), cancel).ConfigureAwait(false);
        IReadOnlyList<AiUsageLimit>? limits = status == HttpStatusCode.OK && body != null ? ParsePeriod(body) : null;
        if (limits is not { Count: > 0 } && status != HttpStatusCode.TooManyRequests && AccountId(claims.Subject) is { } account)
        {
            var summary = await SendAsync(Summary(account, token), cancel).ConfigureAwait(false);
            if (summary.Status == HttpStatusCode.OK && summary.Body != null) limits = ParseSummary(summary.Body);
            if (limits is not { Count: > 0 } && status == HttpStatusCode.OK) (status, retryAfter) = (summary.Status, summary.RetryAfter);
        }

        if (limits is { Count: > 0 })
        {
            Limits = limits;
            FetchedAt = nowUtc;
            Problem = null;
            _rateLimited = 0;
            return;
        }
        switch (status)
        {
            case HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden:
                Problem = "Sign-in no longer valid · open Cursor once";
                break;
            case HttpStatusCode.TooManyRequests:
                var backoff = TimeSpan.FromSeconds(Math.Min(60 * Math.Pow(2, _rateLimited++), MaxBackoff.TotalSeconds));
                if (retryAfter > backoff) backoff = retryAfter.Value;
                _waitUntil = nowUtc + backoff;
                Problem = "Asked too often · trying again later";
                break;
            case HttpStatusCode.OK:
                Problem = "No usage reported for this plan";
                break;
            default:
                Problem = status == 0 ? "Offline" : $"Cursor answered {(int)status}";
                break;
        }
    }

    static HttpRequestMessage Period(string token)
    {
        var request = new HttpRequestMessage(HttpMethod.Post, PeriodEndpoint) { Content = new StringContent("{}", Encoding.UTF8, "application/json") };
        request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", token);
        request.Headers.Add("Connect-Protocol-Version", "1");
        return request;
    }

    static HttpRequestMessage Summary(string account, string token)
    {
        var request = new HttpRequestMessage(HttpMethod.Get, SummaryEndpoint);
        request.Headers.Accept.Add(new MediaTypeWithQualityHeaderValue("application/json"));
        // The dashboard's session cookie is "<user id>::<token>", the colons URL-encoded.
        request.Headers.Add("Cookie", "WorkosCursorSessionToken=" + Uri.EscapeDataString(account) + "%3A%3A" + token);
        return request;
    }

    static async Task<(HttpStatusCode Status, string? Body, TimeSpan? RetryAfter)> SendAsync(HttpRequestMessage request, CancellationToken cancel)
    {
        try
        {
            using (request)
            using (var response = await Http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, cancel).ConfigureAwait(false))
            {
                TimeSpan? retry = response.Headers.RetryAfter is { } r ? r.Delta ?? (r.Date - DateTimeOffset.UtcNow) : null;
                string? body = response.IsSuccessStatusCode ? await BoundedIo.ReadStringAsync(response.Content, MaxResponseBytes, cancel).ConfigureAwait(false) : null;
                return (response.StatusCode, body, retry);
            }
        }
        catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException or IOException or InvalidOperationException)
        {
            return (0, null, null);
        }
    }

    /// <summary>The stored value is the bare JWT, sometimes JSON-quoted. Anything else is refused, never sent.</summary>
    internal static string? Clean(string raw)
    {
        string token = raw.Trim();
        if (token.Length > 1 && token[0] == '"' && token[^1] == '"') token = token[1..^1];
        if (token.Length is < 20 or > 8192 || token.Count(c => c == '.') != 2) return null;
        foreach (char c in token) if (!(char.IsAsciiLetterOrDigit(c) || c is '-' or '_' or '.')) return null;
        return token;
    }

    /// <summary>The JWT's subject and expiry, read without checking its signature (only to avoid sending a dead one).</summary>
    internal static (string? Subject, DateTime? ExpiresAt) Claims(string token)
    {
        try
        {
            string payload = token.Split('.')[1].Replace('-', '+').Replace('_', '/');
            payload = payload.PadRight(payload.Length + (4 - payload.Length % 4) % 4, '=');
            using var json = JsonDocument.Parse(Convert.FromBase64String(payload));
            var root = json.RootElement;
            string? subject = Field(root, "sub") is { ValueKind: JsonValueKind.String } s ? s.GetString() : null;
            DateTime? exp = Field(root, "exp") is { ValueKind: JsonValueKind.Number } e && e.TryGetInt64(out long seconds) && seconds > 0
                ? DateTimeOffset.FromUnixTimeSeconds(Math.Min(seconds, 253402300799)).UtcDateTime : null;
            return (subject, exp);
        }
        catch (Exception ex) when (ex is FormatException or JsonException or IndexOutOfRangeException) { return (null, null); }
    }

    /// <summary>The account part of a subject like <c>auth0|user_01…</c>: what the dashboard cookie starts with.</summary>
    internal string? AccountId(string? subject) => AccountIdFrom(subject) ?? AccountIdFrom(CliAuthId());

    internal static string? AccountIdFrom(string? subject)
    {
        if (string.IsNullOrWhiteSpace(subject)) return null;
        string id = subject[(subject.LastIndexOf('|') + 1)..].Trim();
        return id.Length is > 0 and <= 128 && id.All(c => char.IsAsciiLetterOrDigit(c) || c is '_' or '-') ? id : null;
    }

    string? CliAuthId()
    {
        try
        {
            if (!File.Exists(_cliConfig) || SecurityGuards.IsLink(_cliConfig) || new FileInfo(_cliConfig).Length > 256 * 1024) return null;
            using var json = JsonDocument.Parse(File.ReadAllBytes(_cliConfig));
            return Field(Field(json.RootElement, "authInfo"), "authId") is { ValueKind: JsonValueKind.String } id ? id.GetString() : null;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { return null; }
    }

    // ───────────── replies ─────────────

    /// <summary><c>GetCurrentPeriodUsage</c>: <c>planUsage</c> with the percentages, the period as epoch-ms strings or ISO.</summary>
    internal static IReadOnlyList<AiUsageLimit> ParsePeriod(string body)
    {
        try
        {
            using var json = JsonDocument.Parse(body);
            var root = json.RootElement;
            return Percentages(Field(root, "planUsage"), When(Field(root, "billingCycleStart")), When(Field(root, "billingCycleEnd")));
        }
        catch (JsonException) { return Array.Empty<AiUsageLimit>(); }
    }

    /// <summary><c>usage-summary</c>: <c>individualUsage.plan</c> with percentages, or <c>overall</c> used/limit (team plans).</summary>
    internal static IReadOnlyList<AiUsageLimit> ParseSummary(string body)
    {
        try
        {
            using var json = JsonDocument.Parse(body);
            var root = json.RootElement;
            DateTime? start = When(Field(root, "billingCycleStart")), end = When(Field(root, "billingCycleEnd"));
            var individual = Field(root, "individualUsage");
            var limits = Percentages(Field(individual, "plan"), start, end);
            if (limits.Count > 0) return limits;
            var overall = Field(individual, "overall");
            if (Num(overall, "limit") is { } limit && limit > 0 && Num(overall, "used") is { } used)
                return new[] { new AiUsageLimit(Math.Clamp(used * 100 / limit, 0, 100), Minutes(start, end), end) { Label = "Included usage" } };
            return Array.Empty<AiUsageLimit>();
        }
        catch (JsonException) { return Array.Empty<AiUsageLimit>(); }
    }

    static IReadOnlyList<AiUsageLimit> Percentages(JsonElement plan, DateTime? start, DateTime? end)
    {
        if (plan.ValueKind != JsonValueKind.Object) return Array.Empty<AiUsageLimit>();
        double? total = Num(plan, "totalPercentUsed"), auto = Num(plan, "autoPercentUsed"), api = Num(plan, "apiPercentUsed");
        total ??= auto != null || api != null ? Math.Max(auto ?? 0, api ?? 0) : null;
        if (total == null) return Array.Empty<AiUsageLimit>();
        int? minutes = Minutes(start, end);
        bool paused = Field(plan, "enabled").ValueKind == JsonValueKind.False;
        var limits = new List<AiUsageLimit> { new(Math.Clamp(total.Value, 0, 100), minutes, end) { Label = "Included usage", IsDisabled = paused } };
        // The split only says something when both parts are reported.
        if (auto != null && api != null)
        {
            limits.Add(new AiUsageLimit(Math.Clamp(auto.Value, 0, 100), minutes, end) { Label = "Auto and Composer", Group = "By model" });
            limits.Add(new AiUsageLimit(Math.Clamp(api.Value, 0, 100), minutes, end) { Label = "API models", Group = "By model" });
        }
        return limits;
    }

    /// <summary>The period's length, rounded to a day once it is a day or more (a billing month isn't exactly 30 days).</summary>
    static int? Minutes(DateTime? start, DateTime? end)
    {
        if (start is not { } s || end is not { } e || e <= s) return null;
        double minutes = (e - s).TotalMinutes;
        if (minutes >= 1440) minutes = Math.Round(minutes / 1440) * 1440;
        return minutes is > 0 and < int.MaxValue ? (int)Math.Round(minutes) : null;
    }

    /// <summary>A time as epoch milliseconds (number or string) or an ISO string.</summary>
    internal static DateTime? When(JsonElement value)
    {
        long ms;
        switch (value.ValueKind)
        {
            case JsonValueKind.Number when value.TryGetInt64(out ms):
                break;
            case JsonValueKind.String when long.TryParse(value.GetString(), NumberStyles.None, CultureInfo.InvariantCulture, out ms):
                break;
            case JsonValueKind.String when DateTimeOffset.TryParse(value.GetString(), CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out var date):
                return date.UtcDateTime;
            default:
                return null;
        }
        return ms is > 0 and < 253402300799999 ? DateTimeOffset.FromUnixTimeMilliseconds(ms).UtcDateTime : null;
    }

    static JsonElement Field(JsonElement element, string key) => AiUsageReader.Property(element, key);

    static double? Num(JsonElement element, string key)
        => Field(element, key) is { ValueKind: JsonValueKind.Number } n && n.TryGetDouble(out double value) && double.IsFinite(value) ? value : null;
}

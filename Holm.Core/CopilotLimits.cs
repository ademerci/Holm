using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch;

/// <summary>
/// GitHub Copilot's monthly quotas (premium requests, and chat and completions on the free plan), as the editors show
/// them. The GitHub sign-in comes from the file the Copilot editor plugins keep (<c>github-copilot/apps.json</c> or
/// <c>hosts.json</c>); it is only read, and only sent to api.github.com. At most one request every five minutes.
/// </summary>
internal sealed class CopilotLimits
{
    const string Endpoint = "https://api.github.com/copilot_internal/user";
    const int MaxResponseBytes = 256 * 1024, MaxFileBytes = 64 * 1024;
    internal static readonly TimeSpan Floor = TimeSpan.FromMinutes(5);
    static readonly TimeSpan MaxBackoff = TimeSpan.FromMinutes(15);

    static readonly HttpClient Http = CreateHttpClient();

    static HttpClient CreateHttpClient()
    {
        var handler = SecurityGuards.CreateSafeHttpHandler(allowRedirects: false);
        handler.PooledConnectionLifetime = TimeSpan.FromMinutes(10);
        string version = typeof(CopilotLimits).Assembly.GetName().Version?.ToString(3) ?? "1";
        return new HttpClient(handler)
        {
            Timeout = TimeSpan.FromSeconds(15),
            DefaultRequestHeaders =
            {
                UserAgent = { new ProductInfoHeaderValue("Holm", version) },
                Accept = { new MediaTypeWithQualityHeaderValue("application/json") },
            },
        };
    }

    readonly string _dir;
    DateTime _lastAttempt = DateTime.MinValue, _waitUntil = DateTime.MinValue;
    int _rateLimited;

    /// <param name="dir">The <c>github-copilot</c> folder the editor plugins write.</param>
    public CopilotLimits(string dir) => _dir = dir;

    public static string DefaultDirectory(string home, string localAppData)
    {
        string config = OperatingSystem.IsWindows() ? localAppData
            : Environment.GetEnvironmentVariable("XDG_CONFIG_HOME") is { Length: > 0 } xdg && Path.IsPathFullyQualified(xdg) ? xdg
            : Path.Combine(home, ".config");
        return Path.Combine(config, "github-copilot");
    }

    public IReadOnlyList<AiUsageLimit> Limits { get; private set; } = Array.Empty<AiUsageLimit>();
    public DateTime? FetchedAt { get; private set; }
    public string? Problem { get; private set; }
    public bool IsStale(DateTime nowUtc) => FetchedAt is { } at && (nowUtc - at > Floor + Floor || Limits.Any(l => l.ResetsAt <= nowUtc));

    public async Task RefreshAsync(DateTime nowUtc, CancellationToken cancel = default)
    {
        if (nowUtc - _lastAttempt < Floor || nowUtc < _waitUntil) return;
        _lastAttempt = nowUtc;
        if (ReadToken() is not { } token) { Problem = null; return; } // no editor plugin signed in: nothing to show

        HttpStatusCode status;
        string? body = null;
        TimeSpan? retryAfter = null;
        try
        {
            using var request = new HttpRequestMessage(HttpMethod.Get, Endpoint);
            request.Headers.Authorization = new AuthenticationHeaderValue("token", token);
            request.Headers.Add("X-GitHub-Api-Version", "2025-04-01");
            using var response = await Http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, cancel).ConfigureAwait(false);
            status = response.StatusCode;
            retryAfter = response.Headers.RetryAfter is { } r ? r.Delta ?? (r.Date - DateTimeOffset.UtcNow) : null;
            if (response.IsSuccessStatusCode) body = await BoundedIo.ReadStringAsync(response.Content, MaxResponseBytes, cancel).ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is HttpRequestException or TaskCanceledException or IOException or InvalidOperationException) { status = 0; }

        if (status == HttpStatusCode.OK && body != null && Parse(body) is { Count: > 0 } limits)
        {
            Limits = limits;
            FetchedAt = nowUtc;
            Problem = null;
            _rateLimited = 0;
            return;
        }
        switch (status)
        {
            case HttpStatusCode.OK:
                Problem = "No quotas reported for this plan";
                break;
            case HttpStatusCode.Unauthorized or HttpStatusCode.NotFound:
                Problem = "Sign-in no longer valid · sign in to Copilot in your editor";
                break;
            case HttpStatusCode.Forbidden or HttpStatusCode.TooManyRequests:
                var backoff = TimeSpan.FromSeconds(Math.Min(60 * Math.Pow(2, _rateLimited++), MaxBackoff.TotalSeconds));
                if (retryAfter > backoff) backoff = retryAfter.Value;
                _waitUntil = nowUtc + backoff;
                Problem = "Asked too often · trying again later";
                break;
            default:
                Problem = status == 0 ? "Offline" : $"GitHub answered {(int)status}";
                break;
        }
    }

    string? ReadToken()
    {
        foreach (string name in new[] { "apps.json", "hosts.json" })
        {
            try
            {
                string path = Path.Combine(_dir, name);
                if (!File.Exists(path) || SecurityGuards.IsLink(path) || new FileInfo(path).Length is <= 0 or > MaxFileBytes) continue;
                using var json = JsonDocument.Parse(File.ReadAllBytes(path));
                if (TokenFrom(json.RootElement) is { } token) return token;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { }
        }
        return null;
    }

    /// <summary>The github.com entry's <c>oauth_token</c>: keys are "github.com" or "github.com:&lt;app id&gt;".</summary>
    internal static string? TokenFrom(JsonElement root)
    {
        if (root.ValueKind != JsonValueKind.Object) return null;
        foreach (var entry in root.EnumerateObject())
        {
            if (entry.Name != "github.com" && !entry.Name.StartsWith("github.com:", StringComparison.Ordinal)) continue;
            if (Field(entry.Value, "oauth_token") is { ValueKind: JsonValueKind.String } t && t.GetString() is { Length: >= 20 and <= 512 } token
                && token.All(c => char.IsAsciiLetterOrDigit(c) || c is '_' or '-'))
                return token;
        }
        return null;
    }

    /// <summary>
    /// <c>quota_snapshots</c> (paid plans: <c>premium_interactions</c>, <c>chat</c>, <c>completions</c>, each with
    /// <c>percent_remaining</c> or <c>entitlement</c>/<c>remaining</c>, and <c>unlimited</c>) or, on the free plan,
    /// <c>monthly_quotas</c> with what is left in <c>limited_user_quotas</c>. Unlimited quotas are left out.
    /// </summary>
    internal static IReadOnlyList<AiUsageLimit> Parse(string body)
    {
        try
        {
            using var json = JsonDocument.Parse(body);
            var root = json.RootElement;
            DateTime? reset = Date(Field(root, "quota_reset_date_utc")) ?? Date(Field(root, "quota_reset_date")) ?? Date(Field(root, "limited_user_reset_date"));
            var limits = new List<AiUsageLimit>();
            var snapshots = Field(root, "quota_snapshots");
            foreach (var (key, label) in new[] { ("premium_interactions", "Premium requests"), ("chat", "Chat"), ("completions", "Code completions") })
            {
                var quota = Field(snapshots, key);
                if (quota.ValueKind != JsonValueKind.Object || Field(quota, "unlimited").ValueKind == JsonValueKind.True) continue;
                double? used = Num(quota, "percent_remaining") is { } left ? 100 - left
                    : Num(quota, "entitlement") is { } all && all > 0 && Num(quota, "remaining") is { } rest ? (all - rest) * 100 / all
                    : null;
                if (used is { } percent) limits.Add(new AiUsageLimit(Math.Clamp(percent, 0, 100), null, reset) { Label = label });
            }
            if (limits.Count > 0) return limits;

            var monthly = Field(root, "monthly_quotas");
            var remaining = Field(root, "limited_user_quotas");
            foreach (var (key, label) in new[] { ("chat", "Chat"), ("completions", "Code completions") })
                if (Num(monthly, key) is { } all && all > 0 && Num(remaining, key) is { } rest)
                    limits.Add(new AiUsageLimit(Math.Clamp((all - rest) * 100 / all, 0, 100), null, reset) { Label = label });
            return limits;
        }
        catch (JsonException) { return Array.Empty<AiUsageLimit>(); }
    }

    static DateTime? Date(JsonElement value)
        => value.ValueKind == JsonValueKind.String
           && DateTimeOffset.TryParse(value.GetString(), CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out var date) ? date.UtcDateTime : null;

    static JsonElement Field(JsonElement element, string key) => AiUsageReader.Property(element, key);

    static double? Num(JsonElement element, string key)
        => Field(element, key) is { ValueKind: JsonValueKind.Number } n && n.TryGetDouble(out double value) && double.IsFinite(value) ? value : null;
}

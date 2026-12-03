using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch;

/// <summary>Uses the connection descriptor created by the signed-in Antigravity desktop app.</summary>
internal static class AntigravityDesktopQuota
{
    const int MaxDescriptor = 4 * 1024, MaxResponse = 128 * 1024;
    const string QuotaPath = "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";

    static readonly HttpClient Local = new(new HttpClientHandler
    {
        UseProxy = false,
        UseCookies = false,
        AllowAutoRedirect = false,
    });

    public static async Task<IReadOnlyList<AiUsageLimit>> ReadAsync(string home)
    {
        if (string.IsNullOrEmpty(home)) return Array.Empty<AiUsageLimit>();
        string directory = Path.Combine(home, ".gemini", "antigravity", "daemon");
        if (!Directory.Exists(directory)) return Array.Empty<AiUsageLimit>();

        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(4));
        try
        {
            var files = new DirectoryInfo(directory).EnumerateFiles("hub_*.json", new EnumerationOptions
            {
                IgnoreInaccessible = true, AttributesToSkip = FileAttributes.ReparsePoint,
            });
            foreach (var file in files.OrderByDescending(file => file.LastWriteTimeUtc))
            {
                if (timeout.IsCancellationRequested) break;
                try
                {
                    var limits = await ReadEndpointAsync(file, timeout.Token).ConfigureAwait(false);
                    if (limits.Count > 0) return limits;
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or HttpRequestException) { }
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or OperationCanceledException) { }
        return Array.Empty<AiUsageLimit>();
    }

    static async Task<IReadOnlyList<AiUsageLimit>> ReadEndpointAsync(FileInfo descriptor, CancellationToken token)
    {
        if (descriptor.Length > MaxDescriptor) return Array.Empty<AiUsageLimit>();
        using var file = new FileStream(descriptor.FullName, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        var buffer = new byte[MaxDescriptor + 1];
        int length = file.ReadAtLeast(buffer, buffer.Length, false);
        if (length > MaxDescriptor) return Array.Empty<AiUsageLimit>();
        using var data = JsonDocument.Parse(buffer.AsMemory(0, length));
        var root = data.RootElement;
        int port = Integer(root, "httpPort"), pid = Integer(root, "pid");
        if (port is < 1 or > 65535 || pid < 1 || descriptor.Name != $"hub_{port}.json"
            || !IsDesktopServer(pid, descriptor.LastWriteTimeUtc)) return Array.Empty<AiUsageLimit>();

        var csrf = AiUsageReader.Property(root, "csrfToken");
        if (csrf.ValueKind != JsonValueKind.String || csrf.GetString() is not { Length: > 0 and <= 256 } requestToken
            || requestToken.Any(c => c is < '!' or > '~')) return Array.Empty<AiUsageLimit>();

        var uri = new UriBuilder(Uri.UriSchemeHttp, IPAddress.Loopback.ToString(), port, QuotaPath).Uri;
        using var request = new HttpRequestMessage(HttpMethod.Post, uri) { Content = new StringContent("{}", Encoding.UTF8, "application/json") };
        request.Headers.Add("x-codeium-csrf-token", requestToken);
        using var response = await Local.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, token).ConfigureAwait(false);
        if (!response.IsSuccessStatusCode || response.Content.Headers.ContentLength > MaxResponse) return Array.Empty<AiUsageLimit>();
        using var stream = await response.Content.ReadAsStreamAsync(token).ConfigureAwait(false);
        buffer = new byte[MaxResponse + 1];
        length = await stream.ReadAtLeastAsync(buffer, buffer.Length, false, token).ConfigureAwait(false);
        return length <= MaxResponse ? AntigravityLimits.ParseDesktop(buffer.AsMemory(0, length)) : Array.Empty<AiUsageLimit>();
    }

    static int Integer(JsonElement root, string name)
        => AiUsageReader.Property(root, name) is { ValueKind: JsonValueKind.Number } value && value.TryGetInt32(out int result) ? result : 0;

    static bool IsDesktopServer(int pid, DateTime descriptorWritten)
    {
        try
        {
            using var process = Process.GetProcessById(pid);
            if (process.StartTime.ToUniversalTime() > descriptorWritten || process.MainModule?.FileName is not { Length: > 0 } executable) return false;
            string name = Path.GetFileNameWithoutExtension(executable);
            var parent = Directory.GetParent(executable);
            return (name == "language_server" || name.StartsWith("language_server_", StringComparison.Ordinal))
                && parent is { Name: "bin", Parent: { Name: "resources" } resources }
                && File.Exists(Path.Combine(resources.FullName, "app.asar"));
        }
        catch (Exception ex) when (ex is ArgumentException or InvalidOperationException or Win32Exception or NotSupportedException or IOException) { return false; }
    }
}

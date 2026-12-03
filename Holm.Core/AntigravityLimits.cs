using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch;

/// <summary>Reads the signed-in Antigravity desktop app or CLI quota report.</summary>
internal sealed class AntigravityLimits(string home, string localAppData)
{
    static readonly TimeSpan RefreshInterval = TimeSpan.FromMinutes(5);
    const int MaxOutput = 128 * 1024;
    DateTime _nextAttempt;

    public IReadOnlyList<AiUsageLimit> Limits { get; private set; } = Array.Empty<AiUsageLimit>();
    public DateTime? FetchedAt { get; private set; }
    public bool IsStale(DateTime now) => FetchedAt is { } at && (now - at > RefreshInterval || Limits.Any(limit => limit.ResetsAt <= now));

    public async Task RefreshAsync(DateTime now)
    {
        if (now < _nextAttempt) return;
        _nextAttempt = now.AddMinutes(1);
        var limits = await AntigravityDesktopQuota.ReadAsync(home).ConfigureAwait(false);
        if (limits.Count == 0) limits = await ReadCliAsync().ConfigureAwait(false);
        if (limits.Count == 0) return;
        Limits = limits;
        FetchedAt = now;
        _nextAttempt = now + RefreshInterval;
    }

    async Task<IReadOnlyList<AiUsageLimit>> ReadCliAsync()
    {
        string? executable = FindCli();
        if (executable == null) return Array.Empty<AiUsageLimit>();

        var start = new ProcessStartInfo(executable)
        {
            WorkingDirectory = home,
            UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardError = true, RedirectStandardOutput = true,
        };
        foreach (string argument in new[] { "-p", "/usage", "--output-format", "json" }) start.ArgumentList.Add(argument);

        using var process = new Process { StartInfo = start };
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(12));
        try
        {
            if (!process.Start()) return Array.Empty<AiUsageLimit>();
            process.StandardInput.Close();
            var stderr = process.StandardError.BaseStream.CopyToAsync(Stream.Null, timeout.Token);
            var output = new char[MaxOutput];
            int length = await process.StandardOutput.ReadBlockAsync(output, timeout.Token).ConfigureAwait(false);
            if (length == output.Length) return Array.Empty<AiUsageLimit>();
            await process.WaitForExitAsync(timeout.Token).ConfigureAwait(false);
            await stderr.ConfigureAwait(false);
            if (process.ExitCode == 0) return Parse(output.AsMemory(0, length));
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException or InvalidOperationException or System.ComponentModel.Win32Exception) { }
        finally
        {
            await timeout.CancelAsync().ConfigureAwait(false);
            try { if (!process.HasExited) process.Kill(entireProcessTree: true); }
            catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception) { }
        }
        return Array.Empty<AiUsageLimit>();
    }

    string? FindCli()
    {
        bool windows = OperatingSystem.IsWindows();
        string name = windows ? "agy.exe" : "agy";
        string defaultDirectory = windows ? Path.Combine(localAppData, "agy", "bin") : Path.Combine(home, ".local", "bin");
        var path = (Environment.GetEnvironmentVariable("PATH") ?? "").Split(Path.PathSeparator);
        return path.Prepend(defaultDirectory).Select(directory => directory.Trim('"'))
            .Where(Path.IsPathFullyQualified).Select(directory => Path.Combine(directory, name)).FirstOrDefault(File.Exists);
    }

    internal static IReadOnlyList<AiUsageLimit> Parse(ReadOnlyMemory<char> json)
    {
        try
        {
            using var document = JsonDocument.Parse(json);
            var command = Field(document.RootElement, "command");
            return ParseGroups(Field(command, "data"), desktop: false);
        }
        catch (JsonException) { return Array.Empty<AiUsageLimit>(); }
    }

    internal static IReadOnlyList<AiUsageLimit> ParseDesktop(ReadOnlyMemory<byte> json)
    {
        try
        {
            using var document = JsonDocument.Parse(json);
            var response = Field(document.RootElement, "response");
            return ParseGroups(response.ValueKind == JsonValueKind.Object ? response : document.RootElement, desktop: true);
        }
        catch (JsonException) { return Array.Empty<AiUsageLimit>(); }
    }

    static IReadOnlyList<AiUsageLimit> ParseGroups(JsonElement report, bool desktop)
    {
        var groups = Field(report, "groups");
        if (groups.ValueKind != JsonValueKind.Array) return Array.Empty<AiUsageLimit>();
        var limits = new List<AiUsageLimit>();
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var group in groups.EnumerateArray())
        {
            string nameKey = desktop ? "displayName" : "name";
            var buckets = Field(group, "buckets");
            if (buckets.ValueKind != JsonValueKind.Array) continue;
            foreach (var bucket in buckets.EnumerateArray())
            {
                var fraction = Field(bucket, desktop ? "remainingFraction" : "remaining_fraction");
                if (fraction.ValueKind != JsonValueKind.Number || !fraction.TryGetDouble(out double remaining) || remaining is < 0 or > 1) continue;
                string? id = Text(bucket, desktop ? "bucketId" : "id");
                if (string.IsNullOrEmpty(id) || !seen.Add(id)) continue;
                string? groupName = id switch
                {
                    "gemini-weekly" or "gemini-5h" => "Gemini Models",
                    "3p-weekly" or "3p-5h" => "Claude and GPT models",
                    _ => Text(group, nameKey),
                };
                int? minutes = Text(bucket, "window") switch
                {
                    "weekly" => 10080,
                    "five_hour" or "five-hour" or "5h" => 300,
                    _ when id.EndsWith("-weekly", StringComparison.Ordinal) => 10080,
                    _ when id.EndsWith("-5h", StringComparison.Ordinal) => 300,
                    _ => null,
                };
                string? window = minutes switch { 10080 => "Weekly limit", 300 => "5-hour limit", _ => Text(bucket, nameKey) };
                DateTime? reset = DateTimeOffset.TryParse(Text(bucket, desktop ? "resetTime" : "reset_time"), CultureInfo.InvariantCulture,
                    DateTimeStyles.AssumeUniversal, out var date) ? date.UtcDateTime : null;
                limits.Add(new AiUsageLimit(100 * (1 - remaining), minutes, reset)
                {
                    Group = groupName, Label = window, IsDisabled = Field(bucket, "disabled").ValueKind == JsonValueKind.True,
                });
            }
        }
        return limits;
    }

    static JsonElement Field(JsonElement element, string key) => AiUsageReader.Property(element, key);
    static string? Text(JsonElement element, string key) => Field(element, key) is { ValueKind: JsonValueKind.String } value ? value.GetString() : null;
}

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

/// <summary>Reads the authenticated Antigravity CLI's built-in quota report.</summary>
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
        _nextAttempt = now + RefreshInterval;
        string? executable = FindCli();
        if (executable == null) return;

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
            if (!process.Start()) return;
            process.StandardInput.Close();
            var stderr = process.StandardError.BaseStream.CopyToAsync(Stream.Null, timeout.Token);
            var output = new char[MaxOutput];
            int length = await process.StandardOutput.ReadBlockAsync(output, timeout.Token).ConfigureAwait(false);
            if (length == output.Length) return;
            await process.WaitForExitAsync(timeout.Token).ConfigureAwait(false);
            await stderr.ConfigureAwait(false);
            if (process.ExitCode != 0) return;

            var limits = Parse(output.AsMemory(0, length));
            if (limits.Count == 0) return;
            Limits = limits;
            FetchedAt = now;
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException or InvalidOperationException or System.ComponentModel.Win32Exception) { }
        finally
        {
            await timeout.CancelAsync().ConfigureAwait(false);
            try { if (!process.HasExited) process.Kill(entireProcessTree: true); }
            catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception) { }
        }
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
        var limits = new List<AiUsageLimit>();
        try
        {
            using var document = JsonDocument.Parse(json);
            var command = Field(document.RootElement, "command");
            var groups = Field(Field(command, "data"), "groups");
            if (groups.ValueKind != JsonValueKind.Array) return limits;
            var seen = new HashSet<string>(StringComparer.Ordinal);
            foreach (var group in groups.EnumerateArray())
            {
                var buckets = Field(group, "buckets");
                if (buckets.ValueKind != JsonValueKind.Array) continue;
                foreach (var bucket in buckets.EnumerateArray())
                {
                    var fraction = Field(bucket, "remaining_fraction");
                    if (fraction.ValueKind != JsonValueKind.Number || !fraction.TryGetDouble(out double remaining) || remaining is < 0 or > 1) continue;
                    string? id = Text(bucket, "id");
                    if (id == null || !seen.Add(id)) continue;
                    string? name = Text(group, "name");
                    string? groupName = id switch
                    {
                        "gemini-weekly" or "gemini-5h" => "Gemini Models",
                        "3p-weekly" or "3p-5h" => "Claude and GPT models",
                        _ => name,
                    };
                    int? minutes = Text(bucket, "window") switch
                    {
                        "weekly" => 10080,
                        "five_hour" or "five-hour" or "5h" => 300,
                        _ when id.EndsWith("-weekly", StringComparison.Ordinal) => 10080,
                        _ when id.EndsWith("-5h", StringComparison.Ordinal) => 300,
                        _ => null,
                    };
                    string? window = minutes switch { 10080 => "Weekly limit", 300 => "5-hour limit", _ => Text(bucket, "name") };
                    DateTime? reset = DateTimeOffset.TryParse(Text(bucket, "reset_time"), CultureInfo.InvariantCulture,
                        DateTimeStyles.AssumeUniversal, out var date) ? date.UtcDateTime : null;
                    limits.Add(new AiUsageLimit(100 * (1 - remaining), minutes, reset)
                    {
                        Group = groupName, Label = window, IsDisabled = Field(bucket, "disabled").ValueKind == JsonValueKind.True,
                    });
                }
            }
        }
        catch (JsonException) { }
        return limits;
    }

    static JsonElement Field(JsonElement element, string key) => AiUsageReader.Property(element, key);
    static string? Text(JsonElement element, string key) => Field(element, key) is { ValueKind: JsonValueKind.String } value ? value.GetString() : null;
}

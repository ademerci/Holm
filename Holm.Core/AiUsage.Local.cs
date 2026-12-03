using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.Json;

namespace WinNotch;

internal readonly record struct AiLocalEvent(DateTime At, long Tokens, bool IsPrompt);

internal sealed partial class AiUsageReader
{
    static readonly TimeSpan LocalWindow = TimeSpan.FromHours(24);

    IEnumerable<FileInfo> SessionFiles()
    {
        if (_dir.Length == 0) yield break;
        switch (_tool)
        {
            case AiTool.GeminiCli:
                foreach (var project in Directories(Path.Combine(_dir, "tmp")))
                {
                    string chats = Path.Combine(project.FullName, "chats");
                    foreach (var file in Files(chats, "session-*.jsonl")) yield return file;
                    foreach (var file in Files(chats, "session-*.json"))
                        if (!File.Exists(Path.ChangeExtension(file.FullName, ".jsonl"))) yield return file;
                }
                break;
            case AiTool.Antigravity:
                var surfaces = new[] { "antigravity", "antigravity-ide", "antigravity-cli" };
                foreach (var surface in surfaces)
                foreach (var conversation in Directories(Path.Combine(_dir, surface, "brain")))
                {
                    string logs = Path.Combine(conversation.FullName, ".system_generated", "logs");
                    var file = new FileInfo(Path.Combine(logs, "transcript.jsonl"));
                    if (!file.Exists) file = new FileInfo(Path.Combine(logs, "transcript_full.jsonl"));
                    if (file.Exists) yield return file;
                }
                break;
            case AiTool.GitHubCopilot:
                foreach (var session in Directories(Path.Combine(_dir, "session-state")))
                {
                    var file = new FileInfo(Path.Combine(session.FullName, "events.jsonl"));
                    if (file.Exists) yield return file;
                }
                break;
            default:
                string root = _tool == AiTool.Pi ? _dir : Path.Combine(_dir, _tool == AiTool.ClaudeCode ? "projects" : "sessions");
                foreach (var file in Files(root, _tool == AiTool.Codex ? "rollout-*.jsonl" : "*.jsonl", recursive: true)) yield return file;
                break;
        }
    }

    static IEnumerable<DirectoryInfo> Directories(string path) => Directory.Exists(path)
        ? new DirectoryInfo(path).EnumerateDirectories("*", new EnumerationOptions { IgnoreInaccessible = true, AttributesToSkip = FileAttributes.ReparsePoint })
        : Array.Empty<DirectoryInfo>();

    static IEnumerable<FileInfo> Files(string path, string pattern, bool recursive = false) => Directory.Exists(path)
        ? new DirectoryInfo(path).EnumerateFiles(pattern, new EnumerationOptions
        {
            IgnoreInaccessible = true, RecurseSubdirectories = recursive, AttributesToSkip = FileAttributes.ReparsePoint,
        })
        : Array.Empty<FileInfo>();

    AiUsageSnapshot? LocalActivity(DateTime nowUtc)
    {
        var cutoff = nowUtc - LocalWindow;
        long tokens = 0;
        int prompts = 0, sessions = 0;
        var counted = new HashSet<string>(StringComparer.Ordinal);
        foreach (var log in _logs.Values)
        {
            bool used = false;
            foreach (var (key, entry) in log.LocalEvents)
            {
                if (entry.At < cutoff || entry.At > nowUtc) continue;
                // Copilot can copy the same accounting record into a parent and a child transcript.
                if (_tool == AiTool.GitHubCopilot && !counted.Add(key)) continue;
                if (entry.IsPrompt) prompts++;
                tokens += entry.Tokens;
                used = true;
            }
            if (used) sessions++;
        }
        return sessions == 0 ? null : new AiUsageSnapshot(_tool, null, "", null, 0, Array.Empty<AiSession>())
        {
            LocalUsage = new AiLocalUsage(tokens, prompts, sessions),
        };
    }

    void ParseLocal(AiLog log, ReadOnlySpan<byte> line)
    {
        if (_tool == AiTool.GitHubCopilot && line.IndexOf("\"session.usage_record\""u8) < 0 && line.IndexOf("\"user.message\""u8) < 0) return;
        if (_tool == AiTool.Antigravity && line.IndexOf("\"PLANNER_RESPONSE\""u8) < 0 && line.IndexOf("\"USER_INPUT\""u8) < 0) return;
        using var doc = Json(line);
        if (doc == null) return;
        var root = doc.RootElement;
        switch (_tool)
        {
            case AiTool.GeminiCli:
                ReadGeminiMessages(log.LocalEvents, Property(root, "$set"));
                ReadGeminiMessage(log.LocalEvents, root);
                break;
            case AiTool.Antigravity:
                ReadAntigravityStep(log, root);
                break;
            case AiTool.GitHubCopilot:
                ReadCopilotEvent(log, root);
                break;
            case AiTool.Pi:
                ReadPiMessage(log, root);
                break;
        }
    }

    static void UpdateGeminiSnapshot(FileInfo file, AiLog log)
    {
        try
        {
            long length = file.Length;
            var lastWrite = file.LastWriteTimeUtc;
            if (length > FirstRead * 4 || (length == log.Length && lastWrite == log.LastWrite)) return;
            using var stream = new FileStream(file.FullName, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var doc = JsonDocument.Parse(stream);
            log.LocalEvents.Clear();
            ReadGeminiMessages(log.LocalEvents, doc.RootElement);
            (log.Length, log.LastWrite) = (length, lastWrite);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException) { } // retry a snapshot being written
    }

    static void ReadGeminiMessages(Dictionary<string, AiLocalEvent> events, JsonElement root)
    {
        var messages = Property(root, "messages");
        if (messages.ValueKind != JsonValueKind.Array) return;
        foreach (var message in messages.EnumerateArray()) ReadGeminiMessage(events, message);
    }

    static void ReadGeminiMessage(Dictionary<string, AiLocalEvent> events, JsonElement message)
    {
        if (Text(message, "type") != "gemini" || Time(message, "timestamp") is not { } at || Text(message, "id") is not { } id) return;
        long tokens = TokenCount(Property(message, "tokens"), "total");
        if (tokens > 0) events[id] = new(at, tokens, false);
    }

    static void ReadAntigravityStep(AiLog log, JsonElement root)
    {
        if (Text(root, "created_at") is not { } stamp || Time(root, "created_at") is not { } at
            || Text(root, "status") != "DONE" || Property(root, "step_index") is not { ValueKind: JsonValueKind.Number } step) return;
        string? type = Text(root, "type");
        bool prompt = type == "USER_INPUT" && Text(root, "source") == "USER_EXPLICIT";
        long tokens = type == "PLANNER_RESPONSE" && Text(root, "source") == "MODEL"
            ? TokenCount(root, "input_tokens") + TokenCount(root, "cache_read_tokens") + TokenCount(root, "output_tokens") : 0;
        if (prompt || tokens > 0) log.LocalEvents[$"{step.GetRawText()}:{stamp}"] = new(at, tokens, prompt);
    }

    static void ReadCopilotEvent(AiLog log, JsonElement root)
    {
        if (Time(root, "timestamp") is not { } at || Text(root, "id") is not { } id) return;
        var data = Property(root, "data");
        switch (Text(root, "type"))
        {
            case "user.message" when string.IsNullOrEmpty(Text(data, "parentAgentTaskId")):
                log.LocalEvents["prompt:" + (Text(data, "messageId") ?? id)] = new(at, 0, true);
                break;
            case "session.usage_record":
                var usage = Property(data, "usage");
                string? usageId = Text(Property(usage, "accounting"), "usageId");
                long tokens = TokenCount(usage, "inputTokens") + TokenCount(usage, "outputTokens");
                if (tokens > 0) log.LocalEvents["usage:" + (usageId ?? id)] = new(at, tokens, false);
                break;
        }
    }

    static void ReadPiMessage(AiLog log, JsonElement root)
    {
        if (Time(root, "timestamp") is not { } at || Text(root, "id") is not { } id) return;
        string? type = Text(root, "type");
        if (type is "compaction" or "branch_summary")
        {
            long summaryTokens = TokenCount(Property(root, "usage"), "totalTokens");
            if (summaryTokens > 0) log.LocalEvents[id] = new(at, summaryTokens, false);
            return;
        }
        if (type != "message") return;
        var message = Property(root, "message");
        string? role = Text(message, "role");
        long tokens = role == "assistant" ? TokenCount(Property(message, "usage"), "totalTokens") : 0;
        if (role == "user" || tokens > 0) log.LocalEvents[id] = new(at, tokens, role == "user");
    }

    internal static JsonElement Property(JsonElement element, string key)
        => element.ValueKind == JsonValueKind.Object && element.TryGetProperty(key, out var value) ? value : default;

    static long TokenCount(JsonElement element, string key)
        => Property(element, key) is { ValueKind: JsonValueKind.Number } number && number.TryGetInt64(out long value)
            && value is > 0 and <= int.MaxValue ? value : 0;
}

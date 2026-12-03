using WinNotch;

namespace WinNotch.Tests;

public sealed class AdditionalAiUsageTests : IDisposable
{
    readonly string _root = Directory.CreateTempSubdirectory("holm-ai-usage-").FullName;
    readonly DateTime _now = DateTime.UtcNow;

    string Write(string path, string contents)
    {
        var fullPath = Path.Combine(_root, path);
        Directory.CreateDirectory(Path.GetDirectoryName(fullPath)!);
        File.WriteAllText(fullPath, contents);
        return fullPath;
    }

    [Fact]
    public void Gemini_reads_snapshots_and_appended_messages_without_counting_checkpoints_twice()
    {
        string current = $$$$"""{"type":"gemini","timestamp":"{{{{_now:O}}}}","id":"a","tokens":{"input":100,"cached":25,"output":10,"total":110}}""";
        string old = $$$$"""{"type":"gemini","timestamp":"{{{{_now.AddDays(-2):O}}}}","id":"old","tokens":{"total":9999}}""";
        string legacy = $$$$"""{"type":"gemini","timestamp":"{{{{_now:O}}}}","id":"b","tokens":{"total":20}}""";
        Write("tmp/project/chats/session-a.json", $$$$"""{"messages":[{{{{current}}}}]}""");
        string log = Write("tmp/project/chats/session-a.jsonl", $"{current}\n{{\"$set\":{{\"messages\":[{current},{old}]}}}}\n");
        Write("tmp/project/chats/session-b.json", $$$$"""{"messages":[{{{{legacy}}}}]}""");

        var reader = new AiUsageReader(AiTool.GeminiCli, _root);
        Assert.Equal(new AiLocalUsage(130, 0, 2), reader.Read(_now)?.LocalUsage);

        string next = $$$$"""{"type":"gemini","timestamp":"{{{{_now:O}}}}","id":"c","tokens":{"total":13}}""";
        File.AppendAllText(log, next[..^1]);
        Assert.Equal(130, reader.Read(_now)?.LocalUsage?.Tokens);
        File.AppendAllText(log, "}\n");
        Assert.Equal(143, reader.Read(_now)?.LocalUsage?.Tokens);
        Assert.Null(reader.Read(_now.AddHours(25)));
    }

    [Theory]
    [InlineData("antigravity")]
    [InlineData("antigravity-ide")]
    [InlineData("antigravity-cli")]
    public void Antigravity_reads_finished_model_steps_and_only_one_transcript_per_session(string surface)
    {
        string path = $"{surface}/brain/session/.system_generated/logs/";
        string user = $$$$"""{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","status":"DONE","created_at":"{{{{_now:O}}}}"}""";
        string model = $$$$"""{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"{{{{_now:O}}}}","input_tokens":40,"cache_read_tokens":72,"output_tokens":19}""";
        string stream = $$$$"""{"step_index":2,"source":"MODEL","type":"PLANNER_RESPONSE","status":"RUNNING","created_at":"{{{{_now:O}}}}","input_tokens":999}""";
        Write(path + "transcript.jsonl", $"{user}\n{model}\n{model}\n{stream}");
        Write(path + "transcript_full.jsonl", $"{user}\n{model}\n");

        var reader = new AiUsageReader(AiTool.Antigravity, _root);
        Assert.Equal(new AiLocalUsage(131, 1, 1), reader.Read(_now)?.LocalUsage);
        Write(path + "transcript.jsonl", $"{user}\n{model}\n{stream.Replace("RUNNING", "DONE")}");
        Assert.Equal(new AiLocalUsage(1130, 1, 1), reader.Read(_now)?.LocalUsage);
    }

    [Fact]
    public void Copilot_uses_per_call_records_and_skips_replayed_usage_and_cumulative_checkpoints()
    {
        string prompt = $$$$"""{"type":"user.message","id":"prompt","timestamp":"{{{{_now:O}}}}","data":{"messageId":"m"}}""";
        string usage = $$$$"""{"type":"session.usage_record","id":"event","timestamp":"{{{{_now:O}}}}","data":{"usage":{"inputTokens":500,"outputTokens":40,"cacheReadTokens":100,"accounting":{"usageId":"stable"} } } }""";
        string checkpoint = $$$$"""{"type":"session.usage_checkpoint","id":"cp","timestamp":"{{{{_now:O}}}}","data":{"totalPremiumRequests":80}}""";
        Write("session-state/session/events.jsonl", $"{prompt}\n{usage}\n{checkpoint}\n");
        Write("session-state/mirror/events.jsonl", usage.Replace("\"event\"", "\"other\"") + "\n");

        var local = new AiUsageReader(AiTool.GitHubCopilot, _root).Read(_now)?.LocalUsage;
        Assert.NotNull(local);
        Assert.Equal(540, local.Tokens);
        Assert.Equal(1, local.Prompts);
    }

    [Fact]
    public void Pi_counts_recorded_assistant_and_summary_tokens()
    {
        string user = $$$$"""{"type":"message","id":"user","timestamp":"{{{{_now:O}}}}","message":{"role":"user"}}""";
        string answer = $$$$"""{"type":"message","id":"answer","timestamp":"{{{{_now:O}}}}","message":{"role":"assistant","usage":{"totalTokens":150}}}""";
        string summary = $$$$"""{"type":"compaction","id":"summary","timestamp":"{{{{_now:O}}}}","usage":{"totalTokens":90}}""";
        Write("project/session.jsonl", $"{user}\n{answer}\n{summary}\n");

        Assert.Equal(new AiLocalUsage(240, 1, 1), new AiUsageReader(AiTool.Pi, _root).Read(_now)?.LocalUsage);
    }

    [Fact]
    public void Antigravity_quota_keeps_both_model_groups_and_each_reset()
    {
        const string report = """
            {"command":{"data":{"groups":[
              {"name":"Gemini Models","buckets":[
                {"id":"gemini-weekly","remaining_fraction":0.92,"reset_time":"2026-12-09T18:00:00Z"},
                {"id":"gemini-5h","remaining_fraction":0.77,"reset_time":"2026-12-03T22:30:00Z"},
                {"id":"unknown","remaining_fraction":null}]},
              {"name":"Claude and GPT models","buckets":[
                {"id":"3p-weekly","remaining_fraction":0.5,"reset_time":"2026-12-09T22:00:00Z"},
                {"id":"3p-5h","remaining_fraction":0,"reset_time":"2026-12-03T22:48:00Z","disabled":true}]}
            ]}}}
            """;

        var limits = AntigravityLimits.Parse(report.AsMemory());
        Assert.Equal(new[] { "Gemini Models", "Gemini Models", "Claude and GPT models", "Claude and GPT models" }, limits.Select(limit => limit.Group));
        Assert.Equal(new int?[] { 10080, 300, 10080, 300 }, limits.Select(limit => limit.WindowMinutes));
        Assert.Equal(new double[] { 8, 23, 50, 100 }, limits.Select(limit => Math.Round(limit.UsedPercent)));
        Assert.Equal(new DateTime(2026, 12, 3, 22, 48, 0, DateTimeKind.Utc), limits[^1].ResetsAt);
        Assert.True(limits[^1].IsDisabled);
        Assert.Empty(AntigravityLimits.Parse("{bad".AsMemory()));
    }

    [Fact]
    public void Antigravity_desktop_report_yields_all_four_quota_bars()
    {
        const string body = """
            {"response":{"groups":[
              {"displayName":"Gemini Models","buckets":[
                {"bucketId":"gemini-weekly","window":"weekly","remainingFraction":0.92,"resetTime":"2026-12-09T18:00:00Z"},
                {"bucketId":"gemini-5h","window":"5h","remainingFraction":0.77,"resetTime":"2026-12-03T22:30:00Z"}]},
              {"displayName":"Claude and GPT models","buckets":[
                {"bucketId":"3p-weekly","window":"weekly","remainingFraction":0.5,"resetTime":"2026-12-09T22:00:00Z"},
                {"bucketId":"3p-5h","window":"5h","remainingFraction":0,"resetTime":"2026-12-03T22:48:00Z"},
                {"bucketId":"unreported","window":"5h","resetTime":"2026-12-03T22:48:00Z"}]}
            ]}}
            """;

        var limits = AntigravityLimits.ParseDesktop(System.Text.Encoding.UTF8.GetBytes(body));
        Assert.Equal(new[] { "Gemini Models", "Gemini Models", "Claude and GPT models", "Claude and GPT models" }, limits.Select(limit => limit.Group));
        Assert.Equal(new[] { "Weekly limit", "5-hour limit", "Weekly limit", "5-hour limit" }, limits.Select(limit => limit.Name));
        Assert.Equal(new double[] { 8, 23, 50, 100 }, limits.Select(limit => Math.Round(limit.UsedPercent)));
        Assert.Equal(4, limits.Select(limit => limit.ResetsAt).Distinct().Count());
    }

    public void Dispose() => Directory.Delete(_root, recursive: true);
}

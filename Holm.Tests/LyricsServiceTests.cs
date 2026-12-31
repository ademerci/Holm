using System;
using WinNotch;
using Xunit;

namespace Holm.Tests;

public sealed class LyricsServiceTests
{
    [Fact]
    public void ParseLrc_ParsesTimestampsAndMultiTagLines()
    {
        const string lrc = """
            [00:10.50]Let's catch a movie and get caught in the rain
            [00:15.20][01:02.00]Wherever you are is my favourite place
            [00:20.000]And it's a cruel world without you, baby
            """;

        var lines = LyricsService.ParseLrc(lrc);
        Assert.NotNull(lines);
        Assert.Equal(4, lines!.Count);
        Assert.Equal(TimeSpan.FromMilliseconds(10500), lines[0].Time);
        Assert.Equal("Let's catch a movie and get caught in the rain", lines[0].Text);
        Assert.Equal(TimeSpan.FromMilliseconds(15200), lines[1].Time);
        Assert.Equal(TimeSpan.FromMilliseconds(20000), lines[2].Time);
        Assert.Equal(TimeSpan.FromMilliseconds(62000), lines[3].Time);
        Assert.Equal("Wherever you are is my favourite place", lines[3].Text);
    }

    [Fact]
    public void ParseLrc_RejectsPlainUnsyncedLyrics()
    {
        const string plain = "Line one without timestamps\nLine two without timestamps\nLine three";
        Assert.Null(LyricsService.ParseLrc(plain));
        Assert.Null(LyricsService.ParseLrc("[00:10.00]Only one line"));
        Assert.Null(LyricsService.ParseLrc(""));
    }

    [Fact]
    public void FindActive_TracksExactLineAndWordProgress()
    {
        var lines = LyricsService.ParseLrc("[00:10.00]First line here\n[00:14.00]Second line here\n[00:18.00]Third line")!;

        // Before first line
        var before = LyricsService.FindActive(lines, TimeSpan.FromSeconds(5), TimeSpan.FromMinutes(3));
        Assert.Equal(-1, before.Index);

        // Middle of first line (12s into 10s..14s)
        var mid = LyricsService.FindActive(lines, TimeSpan.FromSeconds(12), TimeSpan.FromMinutes(3));
        Assert.Equal(0, mid.Index);
        Assert.InRange(mid.LineProgress, 0.45, 0.75);

        // Second line
        var second = LyricsService.FindActive(lines, TimeSpan.FromSeconds(14.5), TimeSpan.FromMinutes(3));
        Assert.Equal(1, second.Index);
    }

    [Fact]
    public void CleanTitle_StripsRemasterAndFeatSuffixes()
    {
        Assert.Equal("Blinding Lights", LyricsService.CleanTitle("Blinding Lights - Remastered 2020"));
        Assert.Equal("Stay", LyricsService.CleanTitle("Stay (feat. Justin Bieber)"));
        Assert.Equal("Midnight", LyricsService.CleanTitle("Midnight [Deluxe Edition]"));
    }

    [Fact]
    public void ParseExactResponse_RequiresSyncedLyrics()
    {
        const string synced = """{"syncedLyrics":"[00:05.00]Line A\n[00:10.00]Line B"}""";
        var parsed = LyricsService.ParseExactResponse("Song|Artist", synced);
        Assert.NotNull(parsed);
        Assert.Equal("Song|Artist", parsed!.TrackKey);
        Assert.Equal(2, parsed.Lines.Count);

        const string plainOnly = """{"plainLyrics":"Line A\nLine B","syncedLyrics":null}""";
        Assert.Null(LyricsService.ParseExactResponse("Song|Artist", plainOnly));
        Assert.Null(LyricsService.ParseExactResponse("Song|Artist", "{not json"));
    }

    [Fact]
    public void ParseSearchResponse_PicksClosestDurationWithinTolerance()
    {
        const string results = """
            [
                {"duration": 180.0, "plainLyrics": "Plain only"},
                {"duration": 220.0, "syncedLyrics": "[00:05.00]Wrong version\n[00:10.00]Too long"},
                {"duration": 184.0, "syncedLyrics": "[00:05.00]Close match\n[00:10.00]Second line"}
            ]
            """;

        var matched = LyricsService.ParseSearchResponse("Song|Artist", results, TimeSpan.FromSeconds(180));
        Assert.NotNull(matched);
        Assert.Equal("Close match", matched!.Lines[0].Text);

        // Reject when all candidates are more than 12 seconds away from known track duration
        var tooFar = LyricsService.ParseSearchResponse("Song|Artist", results, TimeSpan.FromSeconds(120));
        Assert.Null(tooFar);

        // Unknown track duration (< 5s) still accepts valid synced lyrics
        var unknownDuration = LyricsService.ParseSearchResponse("Song|Artist", results, TimeSpan.Zero);
        Assert.NotNull(unknownDuration);

        // A duration that isn't a number doesn't throw the other matches away
        var odd = LyricsService.ParseSearchResponse("Song|Artist", results.Replace("220.0", "\"3:40\""), TimeSpan.FromSeconds(184));
        Assert.NotNull(odd);
    }

    [Fact]
    public void BuildUrls_UseHttpsLrclibAndPrimaryArtist()
    {
        string getUrl = LyricsService.BuildGetUrl("Song Name", "Artist A", "Album", TimeSpan.FromSeconds(200.4));
        Assert.StartsWith("https://lrclib.net/api/get?", getUrl);
        Assert.Contains("track_name=Song%20Name", getUrl);
        Assert.Contains("artist_name=Artist%20A", getUrl);
        Assert.Contains("album_name=Album", getUrl);
        Assert.Contains("duration=200", getUrl);

        string searchUrl = LyricsService.BuildSearchUrl("Stay", "The Kid LAROI, Justin Bieber");
        Assert.StartsWith("https://lrclib.net/api/search?", searchUrl);
        Assert.Contains("artist_name=The%20Kid%20LAROI", searchUrl);
        Assert.DoesNotContain("Justin", searchUrl);
    }
}

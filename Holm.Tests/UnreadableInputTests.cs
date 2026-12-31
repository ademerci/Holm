using System.Text.Json;

namespace WinNotch.Tests;

/// <summary>Files of other apps in a shape Holm doesn't expect, or busy for a moment.</summary>
public class UnreadableInputTests
{
    static ClaudeLimits.Credential? Credential(string json)
    {
        using var doc = JsonDocument.Parse(json);
        return ClaudeLimits.CredentialFrom(doc.RootElement);
    }

    [Theory]
    [InlineData("[]")]
    [InlineData("""{"claudeAiOauth":"x"}""")]
    [InlineData("""{"claudeAiOauth":{"accessToken":5}}""")]
    [InlineData("""{"accessToken":" "}""")]
    [InlineData("""{"accessToken":"a\r\nX-Other: b"}""")]
    public void A_sign_in_of_another_shape_counts_as_none(string json) => Assert.Null(Credential(json));

    [Fact]
    public void A_sign_in_is_read_with_its_expiry_when_that_is_a_date()
    {
        Assert.Equal(DateTime.UnixEpoch.AddSeconds(2), Credential("""{"claudeAiOauth":{"accessToken":"abc","expiresAt":2000}}""")!.ExpiresAt);
        Assert.Equal("abc", Credential("""{"accessToken":"abc"}""")!.Token);
        Assert.Null(Credential("""{"accessToken":"abc","expiresAt":"soon"}""")!.ExpiresAt);
        Assert.Null(Credential("""{"accessToken":"abc","expiresAt":1e300}""")!.ExpiresAt);
    }

    [Fact]
    public async Task Settings_busy_for_a_moment_are_still_read()
    {
        string path = Path.GetTempFileName();
        try
        {
            File.WriteAllText(path, "{}");
            var held = new FileStream(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None);
            var read = Task.Run(() => AppSettings.ReadPatiently(path));
            await Task.Delay(100);
            held.Dispose();
            Assert.Equal("{}", await read);
        }
        finally { File.Delete(path); }
    }
}

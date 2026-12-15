using System.Text;
using System.Text.Json;
using WinNotch;
using WinNotch.Notify;

namespace WinNotch.Tests;

public class CursorAndCopilotLimitsTests
{
    static string Jwt(string payload)
    {
        static string B64(string s) => Convert.ToBase64String(Encoding.UTF8.GetBytes(s)).TrimEnd('=').Replace('+', '-').Replace('/', '_');
        return B64("{\"alg\":\"HS256\",\"typ\":\"JWT\"}") + "." + B64(payload) + ".c2lnbmF0dXJlc2lnbmF0dXJl";
    }

    // ───────────── Electron safeStorage ─────────────

    [Fact]
    public void SafeStorageGcmOpensWhatWasSealedWithTheLocalStateKey()
    {
        byte[] key = System.Security.Cryptography.RandomNumberGenerator.GetBytes(32), nonce = System.Security.Cryptography.RandomNumberGenerator.GetBytes(12);
        byte[] plain = Encoding.UTF8.GetBytes("eyJ.token.value"), cipher = new byte[plain.Length], tag = new byte[16];
        using (var aes = new System.Security.Cryptography.AesGcm(key, 16)) aes.Encrypt(nonce, plain, cipher, tag);
        byte[] sealedBytes = [.. "v10"u8, .. nonce, .. cipher, .. tag];
        Assert.Equal(plain, ElectronSafeStorage.OpenGcm(sealedBytes, (byte[])key.Clone()));
        sealedBytes[20] ^= 1;
        Assert.ThrowsAny<System.Security.Cryptography.CryptographicException>(() => ElectronSafeStorage.OpenGcm(sealedBytes, (byte[])key.Clone()));
    }

    [Fact]
    public void SafeStorageCbcUsesChromiumsFallbackKey()
    {
        byte[] plain = Encoding.UTF8.GetBytes("eyJ.token.value");
        using var aes = System.Security.Cryptography.Aes.Create();
        aes.Key = ElectronSafeStorage.LinuxFallbackKey();
        byte[] cipher = aes.EncryptCbc(plain, Enumerable.Repeat((byte)' ', 16).ToArray());
        byte[] sealedBytes = [.. "v10"u8, .. cipher];
        Assert.Equal(plain, ElectronSafeStorage.OpenCbc(sealedBytes, ElectronSafeStorage.LinuxFallbackKey()));
        // The fallback key is Chromium's fixed one: PBKDF2-SHA1("peanuts", "saltysalt", 1) → 16 bytes.
        Assert.Equal("fd621fe5a2b402539dfa147ca9272778", Convert.ToHexString(ElectronSafeStorage.LinuxFallbackKey()).ToLowerInvariant());
    }

    [Fact]
    public void SafeStorageLeavesPlainValuesAndRefusesGarbage()
    {
        Assert.Equal((ElectronSafeStorage.Result.NotSealed, "eyJ.a.b"), ElectronSafeStorage.Open("eyJ.a.b", "", null));
        Assert.Equal(ElectronSafeStorage.Result.Failed, ElectronSafeStorage.Open("cursor-safe-storage:v1:%%%", "", null).Result);
        Assert.Equal(ElectronSafeStorage.Result.Failed, ElectronSafeStorage.Open("cursor-safe-storage:v1:" + Convert.ToBase64String(new byte[40]), "", null).Result);
    }

    // ───────────── Cursor ─────────────

    [Fact]
    public void CurrentPeriodGivesTotalThenTheSplitWithAWeeklyWindow()
    {
        const string body = """
            {"billingCycleStart":"1792405460651","billingCycleEnd":"1793010260651",
             "planUsage":{"totalPercentUsed":7.085590465872156,"autoPercentUsed":5.5,"apiPercentUsed":1.5},"enabled":true}
            """;
        var limits = CursorLimits.ParsePeriod(body);
        Assert.Equal(3, limits.Count);
        Assert.Equal("Included usage", limits[0].Label);
        Assert.Equal(7.09, limits[0].UsedPercent, 2);
        Assert.Equal(10080, limits[0].WindowMinutes);
        Assert.Equal(DateTimeOffset.FromUnixTimeMilliseconds(1793010260651).UtcDateTime, limits[0].ResetsAt);
        Assert.Null(limits[0].Group);
        Assert.Equal(("Auto and Composer", "By model", 5.5), (limits[1].Label, limits[1].Group, limits[1].UsedPercent));
        Assert.Equal(("API models", "By model", 1.5), (limits[2].Label, limits[2].Group, limits[2].UsedPercent));
    }

    [Fact]
    public void CurrentPeriodAcceptsIsoTimesAndOnlyATotal()
    {
        const string body = """
            {"billingCycleStart":"2026-10-18T06:32:13.504Z","billingCycleEnd":"2026-11-18T06:32:13.504Z","planUsage":{"totalPercentUsed":120}}
            """;
        var limit = Assert.Single(CursorLimits.ParsePeriod(body));
        Assert.Equal(100, limit.UsedPercent); // clamped
        Assert.Equal(31 * 1440, limit.WindowMinutes);
        Assert.Equal(new DateTime(2026, 11, 18, 6, 32, 13, 504, DateTimeKind.Utc), limit.ResetsAt);
    }

    [Theory]
    [InlineData("{}")]
    [InlineData("{\"planUsage\":{}}")]
    [InlineData("{\"planUsage\":{\"totalPercentUsed\":\"7\"}}")]
    [InlineData("not json")]
    public void CurrentPeriodWithoutPercentagesGivesNothing(string body) => Assert.Empty(CursorLimits.ParsePeriod(body));

    [Fact]
    public void SummaryReadsTheIndividualPlan()
    {
        const string body = """
            {"billingCycleStart":"2026-04-02T14:11:55.000Z","billingCycleEnd":"2026-05-02T14:11:55.000Z","membershipType":"pro",
             "individualUsage":{"plan":{"enabled":true,"used":0,"limit":0,"autoPercentUsed":20,"apiPercentUsed":60,"totalPercentUsed":35},
                                "onDemand":{"enabled":false,"used":0,"limit":null}}}
            """;
        var limits = CursorLimits.ParseSummary(body);
        Assert.Equal(new[] { 35d, 20d, 60d }, limits.Select(l => l.UsedPercent));
        Assert.Equal(30 * 1440, limits[0].WindowMinutes);
    }

    [Fact]
    public void SummaryOfATeamPlanUsesOverallUsedOverLimit()
    {
        const string body = """
            {"billingCycleEnd":"2026-05-02T14:11:55.000Z","membershipType":"enterprise","limitType":"team",
             "individualUsage":{"overall":{"enabled":true,"used":2500,"limit":10000,"remaining":7500}}}
            """;
        var limit = Assert.Single(CursorLimits.ParseSummary(body));
        Assert.Equal(25, limit.UsedPercent);
        Assert.Null(limit.WindowMinutes);
    }

    [Fact]
    public void ADisabledPlanIsMarkedPaused()
    {
        var limit = Assert.Single(CursorLimits.ParsePeriod("{\"planUsage\":{\"totalPercentUsed\":3,\"enabled\":false}}"));
        Assert.True(limit.IsDisabled);
    }

    [Fact]
    public void TokenMustLookLikeAJwt()
    {
        string jwt = Jwt("{\"sub\":\"auth0|user_01ABC\",\"exp\":1900000000}");
        Assert.Equal(jwt, CursorLimits.Clean(jwt));
        Assert.Equal(jwt, CursorLimits.Clean("\"" + jwt + "\"\n"));
        Assert.Null(CursorLimits.Clean("not-a-token-but-long-enough"));
        Assert.Null(CursorLimits.Clean(jwt + "\r\nCookie: x"));
        Assert.Null(CursorLimits.Clean("a.b.c"));
    }

    [Fact]
    public void ClaimsGiveSubjectAndExpiry()
    {
        var (subject, expires) = CursorLimits.Claims(Jwt("{\"sub\":\"google-oauth2|user_01XYZ\",\"exp\":1900000000}"));
        Assert.Equal("google-oauth2|user_01XYZ", subject);
        Assert.Equal(DateTimeOffset.FromUnixTimeSeconds(1900000000).UtcDateTime, expires);
        Assert.Equal((null, null), CursorLimits.Claims("x.%%%.y"));
    }

    [Theory]
    [InlineData("auth0|user_01ABC", "user_01ABC")]
    [InlineData("user_01ABC", "user_01ABC")]
    [InlineData("auth0|bad id;", null)]
    [InlineData("", null)]
    [InlineData(null, null)]
    public void AccountIdIsTheSubjectsLastPart(string? subject, string? expected) => Assert.Equal(expected, CursorLimits.AccountIdFrom(subject));

    [Fact]
    public void TimesAreEpochMillisecondsOrIso()
    {
        using var doc = JsonDocument.Parse("""["1793010260651", 1793010260651, "2026-05-02T14:11:55Z", "soon", -5]""");
        var values = doc.RootElement.EnumerateArray().Select(CursorLimits.When).ToArray();
        var ms = DateTimeOffset.FromUnixTimeMilliseconds(1793010260651).UtcDateTime;
        Assert.Equal(new DateTime?[] { ms, ms, new DateTime(2026, 5, 2, 14, 11, 55, DateTimeKind.Utc), null, null }, values);
    }

    [Fact]
    public void DefaultStateDbIsInCursorsGlobalStorage()
    {
        string path = CursorLimits.DefaultStateDb("/home/me", @"C:\Users\me\AppData\Roaming");
        Assert.EndsWith(Path.Combine("Cursor", "User", "globalStorage", "state.vscdb"), path);
    }

    [Fact]
    public async Task NoCursorStateMeansNothingToShow()
    {
        var limits = new CursorLimits(Path.Combine(Path.GetTempPath(), "holm-no-cursor-" + Guid.NewGuid().ToString("N"), "state.vscdb"), "");
        await limits.RefreshAsync(DateTime.UtcNow);
        Assert.False(limits.IsInstalled);
        Assert.Empty(limits.Limits);
        Assert.Null(limits.Problem);
    }

    [Fact]
    public async Task ExpiredSignInIsNeverSent()
    {
        if (!OperatingSystem.IsWindows()) return; // builds the test database with Windows' own SQLite
        string dir = Path.Combine(Path.GetTempPath(), "holm-cursor-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            string db = Path.Combine(dir, "state.vscdb");
            string jwt = Jwt("{\"sub\":\"auth0|user_01ABC\",\"exp\":1000000000}");
            using (var sqlite = WinSqlite.Open(db))
                sqlite.Execute($"CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB); INSERT INTO ItemTable VALUES ('cursorAuth/accessToken', '{jwt}');");
            var limits = new CursorLimits(db, "");
            await limits.RefreshAsync(DateTime.UtcNow);
            Assert.StartsWith("Sign-in expired", limits.Problem);
            Assert.Empty(limits.Limits);
        }
        finally { try { Directory.Delete(dir, true); } catch (IOException) { } }
    }

    [Fact]
    public void SqliteValueReadsOneKeyReadOnly()
    {
        if (!OperatingSystem.IsWindows()) return;
        string dir = Path.Combine(Path.GetTempPath(), "holm-sqlite-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            string db = Path.Combine(dir, "state.vscdb");
            using (var sqlite = WinSqlite.Open(db))
                sqlite.Execute("CREATE TABLE ItemTable (key TEXT, value BLOB); INSERT INTO ItemTable VALUES ('a', 'one'), ('b''; DROP TABLE ItemTable; --', 'two');");
            Assert.Equal("one", SqliteValue.Read(db, "ItemTable", "key", "value", "a"));
            Assert.Equal("two", SqliteValue.Read(db, "ItemTable", "key", "value", "b'; DROP TABLE ItemTable; --"));
            Assert.Null(SqliteValue.Read(db, "ItemTable", "key", "value", "missing"));
            Assert.Null(SqliteValue.Read(db, "Item\"Table", "key", "value", "a"));
            Assert.Null(SqliteValue.Read(db, "NoSuchTable", "key", "value", "a"));
            Assert.Null(SqliteValue.Read(Path.Combine(dir, "none.db"), "ItemTable", "key", "value", "a"));
            Assert.False(File.Exists(Path.Combine(dir, "none.db")));
        }
        finally { try { Directory.Delete(dir, true); } catch (IOException) { } }
    }

    // ───────────── GitHub Copilot ─────────────

    [Fact]
    public void CopilotReadsLimitedQuotasAndSkipsUnlimitedOnes()
    {
        const string body = """
            {"copilot_plan":"individual","quota_reset_date":"2027-01-01",
             "quota_snapshots":{
               "premium_interactions":{"entitlement":300,"remaining":120,"percent_remaining":40.0,"unlimited":false},
               "chat":{"entitlement":0,"remaining":0,"percent_remaining":100.0,"unlimited":true},
               "completions":{"entitlement":0,"remaining":0,"percent_remaining":100.0,"unlimited":true}}}
            """;
        var limit = Assert.Single(CopilotLimits.Parse(body));
        Assert.Equal(("Premium requests", 60d), (limit.Label, limit.UsedPercent));
        Assert.Equal(new DateTime(2027, 1, 1, 0, 0, 0, DateTimeKind.Utc), limit.ResetsAt);
    }

    [Fact]
    public void CopilotFreePlanComparesMonthlyWithWhatIsLeft()
    {
        const string body = """
            {"copilot_plan":"free","limited_user_reset_date":"2027-01-05",
             "monthly_quotas":{"chat":50,"completions":2000},"limited_user_quotas":{"chat":40,"completions":500}}
            """;
        var limits = CopilotLimits.Parse(body);
        Assert.Equal(new[] { ("Chat", 20d), ("Code completions", 75d) }, limits.Select(l => (l.Label!, l.UsedPercent)));
    }

    [Fact]
    public void CopilotEntitlementWithoutPercentIsComputed()
    {
        var limit = Assert.Single(CopilotLimits.Parse("{\"quota_snapshots\":{\"premium_interactions\":{\"entitlement\":1500,\"remaining\":1200}}}"));
        Assert.Equal(20, limit.UsedPercent);
    }

    [Fact]
    public void CopilotTokenComesFromTheGithubComEntry()
    {
        using var apps = JsonDocument.Parse("""{"github.com:Iv1.b507a08c87ecfe98":{"user":"me","oauth_token":"gho_abcdefghijklmnopqrstuvwxyz0123456789"}}""");
        Assert.Equal("gho_abcdefghijklmnopqrstuvwxyz0123456789", CopilotLimits.TokenFrom(apps.RootElement));
        using var hosts = JsonDocument.Parse("""{"github.com":{"user":"me","oauth_token":"ghu_abcdefghijklmnopqrstuvwxyz"}}""");
        Assert.Equal("ghu_abcdefghijklmnopqrstuvwxyz", CopilotLimits.TokenFrom(hosts.RootElement));
        using var other = JsonDocument.Parse("""{"github.example.com":{"oauth_token":"gho_abcdefghijklmnopqrstuvwxyz"},"github.com":{"oauth_token":"bad token\r\nX: y"}}""");
        Assert.Null(CopilotLimits.TokenFrom(other.RootElement));
    }
}

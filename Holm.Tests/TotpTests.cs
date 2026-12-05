using System;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using Holm.Platform;

namespace WinNotch.Tests;

public sealed class TotpTests : IDisposable
{
    readonly string _folder = Path.Combine(Path.GetTempPath(), "holm-totp-test-" + Guid.NewGuid().ToString("N"));

    public void Dispose()
    {
        try { if (Directory.Exists(_folder)) Directory.Delete(_folder, recursive: true); } catch (IOException) { }
    }

    static TotpEntry Rfc(string asciiKey, string algo, int digits = 8)
        => new() { Title = "RFC", Secret = TotpCode.EncodeBase32(Encoding.ASCII.GetBytes(asciiKey)), Digits = digits, Period = 30, Algorithm = algo };

    const string Key20 = "12345678901234567890";
    const string Key32 = "12345678901234567890123456789012";
    const string Key64 = "1234567890123456789012345678901234567890123456789012345678901234";

    [Theory]
    [InlineData(59L, "94287082", "46119246", "90693936")]
    [InlineData(1111111109L, "07081804", "68084774", "25091201")]
    [InlineData(1111111111L, "14050471", "67062674", "99943326")]
    [InlineData(1234567890L, "89005924", "91819424", "93441116")]
    [InlineData(2000000000L, "69279037", "90698825", "38618901")]
    [InlineData(20000000000L, "65353130", "77737706", "47863826")]
    public void Rfc6238_vectors_match(long time, string sha1, string sha256, string sha512)
    {
        Assert.Equal(sha1, TotpCode.Generate(Rfc(Key20, "SHA1"), time).Code);
        Assert.Equal(sha256, TotpCode.Generate(Rfc(Key32, "SHA256"), time).Code);
        Assert.Equal(sha512, TotpCode.Generate(Rfc(Key64, "SHA512"), time).Code);
    }

    [Fact]
    public void Next_code_is_the_one_of_the_following_period_and_remaining_counts_down()
    {
        var entry = Rfc(Key20, "SHA1");
        var (code, next, remaining, period) = TotpCode.Generate(entry, 59);
        Assert.Equal(1, remaining);
        Assert.Equal(30, period);
        Assert.Equal(TotpCode.Generate(entry, 60).Code, next);
        Assert.Equal(30, TotpCode.Generate(entry, 60).Remaining);
        Assert.NotEqual(code, next);
    }

    [Fact]
    public void Base32_round_trips_and_ignores_spaces_hyphens_and_case()
    {
        byte[] bytes = Enumerable.Range(1, 23).Select(i => (byte)(i * 11)).ToArray();
        string encoded = TotpCode.EncodeBase32(bytes);
        Assert.Equal(bytes, TotpCode.DecodeBase32(encoded));
        Assert.Equal(bytes, TotpCode.DecodeBase32(string.Join(" ", encoded.Chunk(4).Select(c => new string(c))).ToLowerInvariant()));
        Assert.Equal("", TotpCode.NormalizeSecret("not base32: 0189"));
    }

    [Fact]
    public void Parses_otpauth_link_and_formats_digits()
    {
        var parsed = TotpParser.ParseOtpAuthUri("otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&digits=6&period=30");
        Assert.NotNull(parsed);
        Assert.Equal("GitHub", parsed!.Title);
        Assert.Equal("alice", parsed.Account);
        Assert.Equal("JBSWY3DPEHPK3PXP", parsed.Secret);
        Assert.Equal("123 456", TotpCode.Format("123456"));
        Assert.Equal("1234 5678", TotpCode.Format("12345678"));
    }

    [Theory]
    [InlineData("otpauth://hotp/Test?secret=JBSWY3DPEHPK3PXP&counter=1")]
    [InlineData("otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&digits=9")]
    [InlineData("otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&algorithm=MD5")]
    [InlineData("otpauth://totp/Test?secret=!!!")]
    [InlineData("otpauth://totp/Test")]
    public void Refuses_links_it_could_not_make_matching_codes_for(string link)
        => Assert.Null(TotpParser.ParseOtpAuthUri(link));

    static string Migration(byte[] secret, string name, string issuer, int algo, int digits, int type)
    {
        using var inner = new MemoryStream();
        inner.WriteByte((1 << 3) | 2); inner.WriteByte((byte)secret.Length); inner.Write(secret);
        inner.WriteByte((2 << 3) | 2); inner.WriteByte((byte)name.Length); inner.Write(Encoding.UTF8.GetBytes(name));
        inner.WriteByte((3 << 3) | 2); inner.WriteByte((byte)issuer.Length); inner.Write(Encoding.UTF8.GetBytes(issuer));
        inner.WriteByte(4 << 3); inner.WriteByte((byte)algo);
        inner.WriteByte(5 << 3); inner.WriteByte((byte)digits);
        inner.WriteByte(6 << 3); inner.WriteByte((byte)type);
        byte[] innerBytes = inner.ToArray();
        using var outer = new MemoryStream();
        outer.WriteByte((1 << 3) | 2); outer.WriteByte((byte)innerBytes.Length); outer.Write(innerBytes);
        return "otpauth-migration://offline?data=" + Uri.EscapeDataString(Convert.ToBase64String(outer.ToArray()));
    }

    [Fact]
    public void Parses_google_authenticator_migration()
    {
        byte[] secret = Encoding.ASCII.GetBytes("1234567890");
        var list = TotpParser.ParseGoogleMigration(Migration(secret, "alice@test", "Google", algo: 2, digits: 2, type: 2));
        var entry = Assert.Single(list);
        Assert.Equal("Google", entry.Title);
        Assert.Equal("alice@test", entry.Account);
        Assert.Equal(TotpCode.EncodeBase32(secret), entry.Secret);
        Assert.Equal("SHA256", entry.Algorithm);
        Assert.Equal(8, entry.Digits);
    }

    [Fact]
    public void Google_migration_skips_counter_based_and_md5_entries()
    {
        byte[] secret = Encoding.ASCII.GetBytes("1234567890");
        Assert.Empty(TotpParser.ParseGoogleMigration(Migration(secret, "a", "B", algo: 1, digits: 1, type: 1)));
        Assert.Empty(TotpParser.ParseGoogleMigration(Migration(secret, "a", "B", algo: 4, digits: 1, type: 2)));
        Assert.Empty(TotpParser.ParseGoogleMigration(Migration(secret, "a", "B", algo: 1, digits: 3, type: 2)));
        Assert.Empty(TotpParser.ParseGoogleMigration(Migration(secret, "a", "B", algo: 1, digits: 1, type: 3)));
        Assert.Empty(TotpParser.ParseGoogleMigration("otpauth-migration://offline?data=%%%not-base64"));
    }

    [Fact]
    public void Parses_aegis_and_2fas_exports()
    {
        const string aegis = """
            {"version":1,"db":{"entries":[
              {"type":"totp","name":"alice","issuer":"GitHub","info":{"secret":"JBSWY3DPEHPK3PXP","algo":"SHA1","digits":6,"period":30}},
              {"type":"hotp","name":"x","issuer":"Y","info":{"secret":"JBSWY3DPEHPK3PXP","counter":1}},
              {"type":"totp","name":"bad","issuer":"Z","info":{"secret":"JBSWY3DPEHPK3PXP","digits":12}}]}}
            """;
        var a = Assert.Single(TotpParser.ParseAny(aegis));
        Assert.Equal("GitHub", a.Title);
        Assert.Equal("alice", a.Account);

        const string twofas = """
            {"services":[{"name":"Dropbox","secret":"JBSWY3DPEHPK3PXP","otp":{"account":"bob","digits":8,"period":60,"algorithm":"SHA256","tokenType":"TOTP"}},
                         {"name":"Counter","secret":"JBSWY3DPEHPK3PXP","otp":{"tokenType":"HOTP"}},
                         {"name":"Steam","secret":"JBSWY3DPEHPK3PXP","otp":{"tokenType":"STEAM"}}]}
            """;
        var f = Assert.Single(TotpParser.ParseAny(twofas));
        Assert.Equal("Dropbox", f.Title);
        Assert.Equal("bob", f.Account);
        Assert.Equal((8, 60, "SHA256"), (f.Digits, f.Period, f.Algorithm));
    }

    [Fact]
    public void Parses_a_list_of_links_and_a_bare_key()
    {
        var list = TotpParser.ParseAny("otpauth://totp/A?secret=JBSWY3DPEHPK3PXP\r\nnot a link\r\notpauth://totp/B?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        Assert.Equal(new[] { "A", "B" }, list.Select(e => e.Title));
        var bare = Assert.Single(TotpParser.ParseAny("jbsw y3dp ehpk 3pxp", "Mail"));
        Assert.Equal("Mail", bare.Title);
        Assert.Equal("JBSWY3DPEHPK3PXP", bare.Secret);
        Assert.Empty(TotpParser.ParseAny("just some text"));
        Assert.Empty(TotpParser.ParseAny(new string('A', 5_000_000)));
    }

    [Theory]
    [InlineData("otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP", true)]
    [InlineData("JBSW Y3DP EHPK 3PXP", true)]
    [InlineData("jbsw y3dp ehpk 3pxp", true)]
    [InlineData("JBSWY3DPEHPK3PXP", true)]
    [InlineData("hello world this is normal text", false)]
    [InlineData("550e8400-e29b-41d4-a716-446655440000", false)]
    [InlineData("deadbeef0123456789abcdef01234567", false)]
    [InlineData("password2345abcdefg", false)]       // lower case and not in groups: a password, not a key
    [InlineData("AAAAAAAAAAAAAAAA", false)]           // no digit, no variety
    [InlineData("ABABABAB23232323", false)]           // too few different characters
    [InlineData("ABCDEFGHIJKLMNOP", false)]           // letters only
    [InlineData("2345672345672345", false)]           // digits only
    [InlineData("JBSWY3DP", false)]                   // too short
    public void Clipboard_detection_catches_keys_without_false_positives(string text, bool detected)
        => Assert.Equal(detected, TotpParser.DetectInClipboard(text) != null);

    // ───────────── the store ─────────────

    (string Path, UnixIdentityPlatform Identity) Place(string name = "totp.json")
        => (Path.Combine(_folder, name), new UnixIdentityPlatform(Path.Combine(_folder, "keys")));

    static TotpStore Open(string path, IIdentityPlatform identity) => new(path, identity.Protect, identity.Unprotect);

    [Fact]
    public void Store_seals_the_file_and_reloads_it()
    {
        var (path, identity) = Place();
        var store = Open(path, identity);
        var added = store.Add(new TotpEntry { Title = "GitHub", Account = "alice", Secret = "jbsw y3dp ehpk 3pxp" });
        Assert.NotNull(added);

        string onDisk = File.ReadAllText(path);
        Assert.StartsWith("HOLMTOTP1.", onDisk);
        Assert.DoesNotContain("JBSWY3DPEHPK3PXP", onDisk);
        Assert.DoesNotContain("GitHub", onDisk);
        Assert.DoesNotContain("alice", onDisk);

        var reloaded = Open(path, identity);
        var entry = Assert.Single(reloaded.Active);
        Assert.Equal("GitHub", entry.Title);
        Assert.Equal("JBSWY3DPEHPK3PXP", entry.Secret);
        Assert.True(reloaded.HasSecret("JBSW Y3DP EHPK 3PXP"));

        Assert.True(reloaded.Delete(entry.Id));
        Assert.Empty(reloaded.Active);
        Assert.Empty(Open(path, identity).Active);
    }

    [Fact]
    public void Store_never_writes_plain_text_when_it_cannot_seal()
    {
        var (path, _) = Place();
        var store = new TotpStore(path, (_, _) => throw new CryptographicException("no key"), (data, _) => data);

        Assert.Null(store.Add(new TotpEntry { Title = "GitHub", Secret = "JBSWY3DPEHPK3PXP" }));
        Assert.Equal("unsealed", store.LastError);
        Assert.Empty(store.Active);
        Assert.False(File.Exists(path));
        if (Directory.Exists(_folder)) Assert.Empty(Directory.GetFiles(_folder, "*", SearchOption.AllDirectories));
    }

    [Fact]
    public void Store_refuses_a_plain_file_and_keeps_what_it_cannot_open_aside()
    {
        var (path, identity) = Place();
        Directory.CreateDirectory(_folder);
        File.WriteAllText(path, """[{"Id":"1","Title":"Old","Secret":"JBSWY3DPEHPK3PXP"}]""");

        var store = Open(path, identity);
        Assert.True(store.Unreadable);
        Assert.Empty(store.Active);

        Assert.NotNull(store.Add(new TotpEntry { Title = "New", Secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ" }));
        Assert.False(store.Unreadable);
        Assert.StartsWith("HOLMTOTP1.", File.ReadAllText(path));
        Assert.Contains("JBSWY3DPEHPK3PXP", File.ReadAllText(path + ".unreadable"));
    }

    [Fact]
    public void Store_sealed_for_another_user_is_not_opened()
    {
        var (path, identity) = Place();
        Open(path, identity).Add(new TotpEntry { Title = "GitHub", Secret = "JBSWY3DPEHPK3PXP" });

        var other = new UnixIdentityPlatform(Path.Combine(_folder, "other-keys"));
        var store = Open(path, other);
        Assert.True(store.Unreadable);
        Assert.Empty(store.Active);
    }

    [Fact]
    public void Store_deduplicates_by_secret_validates_and_caps_the_list()
    {
        var (path, identity) = Place();
        var store = Open(path, identity);
        Assert.Null(store.Add(new TotpEntry { Title = "Bad", Secret = "not a secret! 0189" }));
        Assert.Null(store.Add(new TotpEntry { Title = "Short", Secret = "ABCDEFG" }));
        Assert.Null(store.Add(new TotpEntry { Title = "Odd", Secret = "JBSWY3DPEHPK3PXP", Digits = 9 }));

        var first = store.Add(new TotpEntry { Title = "A", Secret = "JBSWY3DPEHPK3PXP" });
        var renamed = store.Add(new TotpEntry { Title = "B", Secret = "jbswy3dpehpk3pxp" });
        Assert.Equal(first!.Id, renamed!.Id);
        Assert.Equal("B", Assert.Single(store.Active).Title);

        var many = Enumerable.Range(0, TotpStore.MaxEntries + 20)
            .Select(i => new TotpEntry { Title = "S" + i, Secret = TotpCode.EncodeBase32(BitConverter.GetBytes((long)i + 1000).Concat(new byte[] { 1, 2, 3, 4 }).ToArray()) });
        var added = store.AddMany(many);
        Assert.Equal(TotpStore.MaxEntries - 1, added.Count);
        Assert.Equal(TotpStore.MaxEntries, store.Active.Count);
        Assert.Equal("full", store.LastError);
    }

    [Fact]
    public void Store_raises_Changed_for_changes_only()
    {
        var (path, identity) = Place();
        var store = Open(path, identity);
        int changes = 0;
        store.Changed += () => changes++;

        Assert.Null(store.Add(new TotpEntry { Secret = "nope" }));
        Assert.Equal(0, changes);
        var entry = store.Add(new TotpEntry { Title = "A", Secret = "JBSWY3DPEHPK3PXP" });
        Assert.Equal(1, changes);
        Assert.Empty(store.AddMany(new[] { new TotpEntry { Title = "again", Secret = "JBSWY3DPEHPK3PXP" } }));
        Assert.Equal(1, changes);
        Assert.False(store.Delete("missing"));
        Assert.True(store.Delete(entry!.Id));
        Assert.Equal(2, changes);
    }
}

using System.Collections.Generic;

namespace WinNotch.Sharing;

/// <summary>A badge Holm's developers carry on their profile.</summary>
public enum DevRank { None, Dev, Admin }

/// <summary>
/// Who is one of Holm's developers, by friend public key (<see cref="FriendIdentity.PublicKey"/>). A friend's key is the
/// one their sealed notes opened with, so a rank can't be claimed in a name, status or modified profile, only by holding
/// the private key. To add someone: they send their friend code, and FriendIdentity.ParseFriendCode(code).Key is the key.
/// </summary>
public static class DevRanks
{
    internal static readonly Dictionary<string, DevRank> Keys = new(System.StringComparer.Ordinal)
    {
        ["MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE4deQK2cr3sBQbiXQYb1h-N2XBK0JUQZQjfAkP9o2dvBgSjYVbzKaXpl3DNxyMnCv2pxxmVT_e2C_0KknI8JCgQ"] = DevRank.Admin, // ademerci
        ["MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEojnMDpeYwyzxaulajadKUQaRTZhT9SnnLTXtkVtK7d2P9aSkCA8OYxjRuyG0qG5UzNq1BLRMjXHEJ3drenOcSg"] = DevRank.Dev, // Ayaan
        ["MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEwEQF3LS4YJsRCKGGpz3kfBNoilvQqajERY5z_NJbsHdzuQAqm1c-FdRKTTLDccP4pnMP4_W-Sd1IMl4o1l_A4g"] = DevRank.Dev, // Djordje
        ["MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEJE_0I9Fg5EL2REx7ILt0K-6Y9_bZWmxG1udom3VjmiOVepzGyONONN3djiTBCcPgTizhfMyUUFJyYJod0r5xpQ"] = DevRank.Dev, // ALeandro08 (Security_Cam_1)
        ["MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE1abUo36II9aOliE7OtFDnGy16VpGvVIXObyr8sMQWBDf02hfDE0JZoFAbbV51lKDT5Id-awNs0yEj04Prlx0qw"] = DevRank.Dev, // Lucius
        ["MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE5rDoWJYJgo1Y9MvJD7k3o4rpTWWf1FmcbFKIcyo8dGgEeqwNh-slWPXjoI8rJQU_jGdTHrVtbWS9KRG1bDOc1A"] = DevRank.Dev, // ALeandro08
    };

    public static DevRank Of(string? publicKey)
    {
        if (string.IsNullOrEmpty(publicKey)) return DevRank.None;
        if (Keys.TryGetValue(publicKey, out var rank)) return rank;
        return SharingGuards.TryCanonicalizeP256Key(publicKey, out string canonical) && Keys.TryGetValue(canonical, out rank)
            ? rank : DevRank.None;
    }
}

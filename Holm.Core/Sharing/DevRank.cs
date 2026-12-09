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
    };

    public static DevRank Of(string? publicKey) => publicKey != null && Keys.TryGetValue(publicKey, out var rank) ? rank : DevRank.None;
}

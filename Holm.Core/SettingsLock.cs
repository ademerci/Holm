using System;
using System.Security.Cryptography;
using System.Text;

namespace WinNotch;

/// <summary>
/// Per-device password lock for Holm Settings (PBKDF2-SHA256, 600,000 iterations, random 16-byte salt, constant-time verify).
/// Note: this is a local UI lock for the Settings window, not disk encryption of settings.json.
/// </summary>
public static class SettingsLock
{
    const string Prefix = "v1:";
    const int Iterations = 600_000;
    const int SaltBytes = 16;
    const int HashBytes = 32;

    public static string Hash(string password)
    {
        if (string.IsNullOrEmpty(password)) throw new ArgumentException("Password cannot be empty.", nameof(password));
        byte[] passwordBytes = Encoding.UTF8.GetBytes(password);
        byte[] salt = RandomNumberGenerator.GetBytes(SaltBytes);
        byte[] hash = Array.Empty<byte>();
        try
        {
            hash = Rfc2898DeriveBytes.Pbkdf2(passwordBytes, salt, Iterations, HashAlgorithmName.SHA256, HashBytes);
            return $"{Prefix}{Convert.ToBase64String(salt)}:{Convert.ToBase64String(hash)}";
        }
        finally
        {
            CryptographicOperations.ZeroMemory(passwordBytes);
            CryptographicOperations.ZeroMemory(hash);
        }
    }

    public static bool Verify(string? storedHash, string? password)
    {
        if (string.IsNullOrEmpty(storedHash) || string.IsNullOrEmpty(password) || !storedHash.StartsWith(Prefix, StringComparison.Ordinal))
            return false;
        string[] parts = storedHash[Prefix.Length..].Split(':');
        if (parts.Length != 2) return false;
        byte[] passwordBytes = Array.Empty<byte>();
        byte[] actual = Array.Empty<byte>();
        try
        {
            byte[] salt = Convert.FromBase64String(parts[0]);
            byte[] expected = Convert.FromBase64String(parts[1]);
            if (salt.Length != SaltBytes || expected.Length != HashBytes) return false;
            passwordBytes = Encoding.UTF8.GetBytes(password);
            actual = Rfc2898DeriveBytes.Pbkdf2(passwordBytes, salt, Iterations, HashAlgorithmName.SHA256, HashBytes);
            return CryptographicOperations.FixedTimeEquals(actual, expected);
        }
        catch (FormatException)
        {
            return false;
        }
        finally
        {
            CryptographicOperations.ZeroMemory(passwordBytes);
            CryptographicOperations.ZeroMemory(actual);
        }
    }
}

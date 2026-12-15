using Xunit.Abstractions;
using WinNotch;

namespace WinNotch.Tests;

/// <summary>
/// Asks Cursor and GitHub with this PC's own sign-ins and prints what Holm would show: numbers and problems only,
/// never a token. Excluded from CI (it needs a signed-in Cursor and the network).
/// </summary>
[Trait("Category", "Local")]
public class AiLimitsLocalTests(ITestOutputHelper output)
{
    [Fact]
    public async Task CursorOnThisPc()
    {
        string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        Func<byte[], byte[]>? dpapi = null;
#if HOLM_WINDOWS_TESTS
        dpapi = sealedKey => new Holm.Platform.Windows.WindowsIdentityPlatform().Unprotect(sealedKey, Array.Empty<byte>());
#endif
        var cursor = new CursorLimits(CursorLimits.DefaultStateDb(home, Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData)),
                                      Path.Combine(home, ".cursor", "cli-config.json"), dpapi);
        await cursor.RefreshAsync(DateTime.UtcNow);
        output.WriteLine($"installed={cursor.IsInstalled} problem={cursor.Problem ?? "none"}");
        foreach (var limit in cursor.Limits)
            output.WriteLine($"{limit.Group}/{limit.Label}: {limit.UsedPercent:0.0}% window={limit.WindowMinutes} resets={limit.ResetsAt:u}");
    }

    [Fact]
    public async Task CopilotOnThisPc()
    {
        string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var copilot = new CopilotLimits(CopilotLimits.DefaultDirectory(home, Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)));
        await copilot.RefreshAsync(DateTime.UtcNow);
        output.WriteLine($"problem={copilot.Problem ?? "none"}");
        foreach (var limit in copilot.Limits) output.WriteLine($"{limit.Label}: {limit.UsedPercent:0.0}% resets={limit.ResetsAt:u}");
    }
}

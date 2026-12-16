using Holm.Platform;
using Holm.Platform.Linux;

namespace Holm.Tests.Linux;

public class LinuxMediaKeysTests
{
    [Fact]
    public void Every_media_key_has_one_distinct_keysym()
    {
        var keys = LinuxMediaKeysPlatform.Keys;
        Assert.Equal(Enum.GetValues<MediaKey>().Length, keys.Length);
        Assert.Equal(keys.Length, keys.Select(k => k.Key).Distinct().Count());
        Assert.Equal(keys.Length, keys.Select(k => k.Keysym).Distinct().Count());
        Assert.Contains((0x1008FF13, MediaKey.VolumeUp), keys);
        Assert.Contains((0x1008FF14, MediaKey.PlayPause), keys);
    }

    [Fact]
    public void Keycode_is_read_from_byte_84_of_the_key_event()
    {
        var e = new int[48];
        e[0] = 2; // KeyPress
        e[20] = 0x10; // state (Num Lock)
        e[21] = 121; // keycode
        Assert.Equal(121, LinuxMediaKeysPlatform.KeyCode(e));
    }
}

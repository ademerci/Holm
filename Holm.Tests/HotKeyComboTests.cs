using Holm.Platform;

namespace WinNotch.Tests;

public class HotKeyComboTests
{
    [Theory]
    [InlineData("Ctrl+H", "Ctrl+H")]
    [InlineData("alt+ctrl+n", "Ctrl+Alt+N")]
    [InlineData("Control + Shift + 5", "Ctrl+Shift+5")]
    [InlineData("Super+Space", "Win+Space")]
    [InlineData("F9", "F9")]
    [InlineData("Shift+F12", "Shift+F12")]
    public void Reads_and_writes_a_shortcut(string text, string written)
        => Assert.Equal(written, HotKeyCombo.Parse(text).ToString());

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("H")]            // a letter alone would take it from typing
    [InlineData("Shift+H")]      // Shift alone too
    [InlineData("Ctrl+Escape")]  // not a key the shortcut takes
    [InlineData("Ctrl+F13")]
    [InlineData("Ctrl+Alt")]     // no key
    public void Anything_unusable_falls_back_to_Ctrl_H(string? text)
        => Assert.Equal(HotKeyCombo.Default, HotKeyCombo.Parse(text));

    [Fact]
    public void Windows_and_X11_get_their_own_codes()
    {
        var combo = HotKeyCombo.Parse("Ctrl+Alt+N");
        Assert.Equal((uint)'N', combo.WindowsVirtualKey);
        Assert.Equal(2u | 1u, combo.WindowsModifiers); // MOD_CONTROL | MOD_ALT
        Assert.Equal('n', combo.X11Keysym);
        Assert.Equal(4u | 8u, combo.X11Modifiers);     // ControlMask | Mod1
        var f5 = HotKeyCombo.Parse("Win+F5");
        Assert.Equal(0x74u, f5.WindowsVirtualKey);
        Assert.Equal(8u, f5.WindowsModifiers);
        Assert.Equal(0xFFC2, f5.X11Keysym);
        Assert.Equal(64u, f5.X11Modifiers);
        Assert.Equal(0x20u, HotKeyCombo.Parse("Ctrl+Space").WindowsVirtualKey);
        Assert.Equal(0x20, HotKeyCombo.Parse("Ctrl+Space").X11Keysym);
    }

    [Fact]
    public void The_notch_is_visible_and_Ctrl_H_is_the_shortcut_unless_chosen()
    {
        var settings = new AppSettings();
        Assert.False(settings.HideNotch);
        Assert.Equal(HotKeyCombo.Default, HotKeyCombo.Parse(settings.HotKeyCombo));
    }
}

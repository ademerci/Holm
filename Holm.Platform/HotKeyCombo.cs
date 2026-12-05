using System;
using System.Collections.Generic;
using System.Globalization;

namespace Holm.Platform;

/// <summary>Modifier keys of a <see cref="HotKeyCombo"/>.</summary>
[Flags]
public enum HotKeyModifiers
{
    None = 0,
    Ctrl = 1,
    Alt = 2,
    Shift = 4,
    Win = 8,
}

/// <summary>
/// The key combination that opens and closes the notch from anywhere ("Ctrl+H" by default, Settings › General).
/// A letter, a digit, F1–F12 or Space, with at least Ctrl, Alt or Win (Shift alone would take a letter from typing);
/// F-keys may stand alone. Written as "Ctrl+Alt+N" in the settings.
/// </summary>
public sealed record HotKeyCombo(HotKeyModifiers Modifiers, string Key)
{
    public static readonly HotKeyCombo Default = new(HotKeyModifiers.Ctrl, "H");

    /// <summary>Whether <paramref name="key"/> is one the combination may use: A–Z, 0–9, F1–F12, Space.</summary>
    public static bool IsKey(string? key)
        => key is { Length: 1 } && (key[0] is >= 'A' and <= 'Z' or >= '0' and <= '9')
           || key == "Space"
           || key is { Length: 2 or 3 } && key[0] == 'F' && int.TryParse(key[1..], NumberStyles.None, CultureInfo.InvariantCulture, out int n) && n is >= 1 and <= 12;

    public bool IsFunctionKey => Key.Length > 1 && Key[0] == 'F';

    /// <summary>A key with Ctrl, Alt or Win, or an F-key on its own: something the system hands to us alone.</summary>
    public bool IsValid => IsKey(Key) && (IsFunctionKey || (Modifiers & (HotKeyModifiers.Ctrl | HotKeyModifiers.Alt | HotKeyModifiers.Win)) != 0);

    public override string ToString()
    {
        var parts = new List<string>();
        if (Modifiers.HasFlag(HotKeyModifiers.Ctrl)) parts.Add("Ctrl");
        if (Modifiers.HasFlag(HotKeyModifiers.Alt)) parts.Add("Alt");
        if (Modifiers.HasFlag(HotKeyModifiers.Shift)) parts.Add("Shift");
        if (Modifiers.HasFlag(HotKeyModifiers.Win)) parts.Add("Win");
        parts.Add(Key);
        return string.Join("+", parts);
    }

    /// <summary>"Ctrl+Alt+N" (any order and case, "Control", "Super" and "Meta" too); <see cref="Default"/> for anything invalid.</summary>
    public static HotKeyCombo Parse(string? text)
    {
        if (string.IsNullOrWhiteSpace(text)) return Default;
        var mods = HotKeyModifiers.None;
        string? key = null;
        foreach (string raw in text.Split('+', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            switch (raw.ToLowerInvariant())
            {
                case "ctrl" or "control": mods |= HotKeyModifiers.Ctrl; break;
                case "alt": mods |= HotKeyModifiers.Alt; break;
                case "shift": mods |= HotKeyModifiers.Shift; break;
                case "win" or "super" or "meta" or "cmd": mods |= HotKeyModifiers.Win; break;
                case "space": key = "Space"; break;
                default: key = raw.ToUpperInvariant(); break;
            }
        }
        var combo = key == null ? null : new HotKeyCombo(mods, key);
        return combo is { IsValid: true } ? combo : Default;
    }

    /// <summary>Windows: the virtual-key code (RegisterHotKey).</summary>
    public uint WindowsVirtualKey => Key == "Space" ? 0x20u
        : IsFunctionKey ? 0x70u + (uint)(int.Parse(Key[1..], CultureInfo.InvariantCulture) - 1)
        : Key[0];

    /// <summary>Windows: MOD_ALT 1, MOD_CONTROL 2, MOD_SHIFT 4, MOD_WIN 8.</summary>
    public uint WindowsModifiers => (Modifiers.HasFlag(HotKeyModifiers.Alt) ? 1u : 0) | (Modifiers.HasFlag(HotKeyModifiers.Ctrl) ? 2u : 0)
                                    | (Modifiers.HasFlag(HotKeyModifiers.Shift) ? 4u : 0) | (Modifiers.HasFlag(HotKeyModifiers.Win) ? 8u : 0);

    /// <summary>X11: the keysym (lowercase letters, digits, XK_F1…, XK_space).</summary>
    public int X11Keysym => Key == "Space" ? 0x20
        : IsFunctionKey ? 0xFFBE + int.Parse(Key[1..], CultureInfo.InvariantCulture) - 1
        : char.ToLowerInvariant(Key[0]);

    /// <summary>X11: ShiftMask 1, ControlMask 4, Mod1 (Alt) 8, Mod4 (Super) 64.</summary>
    public uint X11Modifiers => (Modifiers.HasFlag(HotKeyModifiers.Shift) ? 1u : 0) | (Modifiers.HasFlag(HotKeyModifiers.Ctrl) ? 4u : 0)
                                | (Modifiers.HasFlag(HotKeyModifiers.Alt) ? 8u : 0) | (Modifiers.HasFlag(HotKeyModifiers.Win) ? 64u : 0);
}

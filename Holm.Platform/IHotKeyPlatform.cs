using System;

namespace Holm.Platform;

/// <summary>
/// A key combination from anywhere, Ctrl+H unless chosen otherwise (Windows: RegisterHotKey; Linux: a key grab on the
/// X root window). While registered the system hands the combination to Holm alone.
/// </summary>
public interface IHotKeyPlatform
{
    /// <summary>The combination was pressed; raised on any thread.</summary>
    event Action? Pressed;

    /// <summary>Registers <paramref name="combo"/> (null: Ctrl+H). False when another app holds it already.</summary>
    bool Start(HotKeyCombo? combo = null);
    void Stop();
}

/// <summary>For systems without a backend yet.</summary>
public sealed class NoHotKeyPlatform : IHotKeyPlatform
{
    public event Action? Pressed { add { } remove { } }
    public bool Start(HotKeyCombo? combo = null) => false;
    public void Stop() { }
}

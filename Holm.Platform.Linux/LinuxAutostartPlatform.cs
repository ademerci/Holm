using System;
using System.IO;
using System.Linq;
using Holm.Platform;
using WinNotch;

namespace Holm.Platform.Linux;

/// <summary>
/// XDG autostart: a desktop entry in ~/.config/autostart, which every desktop (GNOME, KDE, Xfce, ...) starts at
/// sign-in. It names this very executable, so a moved app is no longer counted as on.
/// </summary>
public sealed class LinuxAutostartPlatform : IAutostartPlatform
{
    readonly string _file;

    public LinuxAutostartPlatform() : this(DefaultFile()) { }
    internal LinuxAutostartPlatform(string file) => _file = file;

    static string DefaultFile()
    {
        string config = Environment.GetEnvironmentVariable("XDG_CONFIG_HOME") is { Length: > 0 } c
            ? c : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".config");
        return Path.Combine(config, "autostart", "holm.desktop");
    }

    public bool CanChange => true;

    public bool IsEnabled
    {
        get
        {
            try { return File.Exists(_file) && File.ReadAllText(_file).Contains("Exec=" + Exec(AppCommand.Current()) + "\n"); }
            catch { return false; }
        }
    }

    public void Set(bool enabled)
    {
        try
        {
            if (!enabled)
            {
                if (File.Exists(_file) && !SecurityGuards.IsLink(_file)) File.Delete(_file);
                return;
            }
            if (SecurityGuards.IsLink(_file)) return;
            SecurityGuards.WritePrivateFile(_file, Entry(AppCommand.Current()));
        }
        catch { }
    }

    internal static string Entry(string[] command) => string.Join("\n",
        "[Desktop Entry]",
        "Type=Application",
        "Name=Holm",
        "Comment=The notch at the top of the screen",
        "Exec=" + Exec(command),
        "Terminal=false",
        "NoDisplay=true",
        "X-GNOME-Autostart-enabled=true",
        "") ;

    /// <summary>The Exec line: each argument quoted, with what the desktop entry specification asks to escape.</summary>
    internal static string Exec(string[] command)
        => string.Join(" ", command.Select(EscapeArg));

    static string EscapeArg(string arg)
    {
        if (arg.IndexOfAny(['\r', '\n', '\0']) >= 0)
            throw new ArgumentException("Autostart command argument cannot contain line breaks or NUL.", nameof(arg));
        return "\""
            + arg.Replace("\\", "\\\\")
                 .Replace("\"", "\\\"")
                 .Replace("`", "\\`")
                 .Replace("$", "\\$")
                 .Replace("%", "%%")
            + "\"";
    }
}

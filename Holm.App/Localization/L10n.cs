using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text.Json;

namespace Holm.App;

internal static class L10n
{
    internal static readonly (string Code, string Label, string? Catalog)[] Languages =
    {
        ("system", "System default", null),
        ("en", "English", null),
        ("de", "Deutsch", "German"),
        ("es", "Español", "Spanish"),
        ("it", "Italiano", "Italian"),
        ("fr", "Français", "French"),
        ("gsw", "Schwiizerdütsch", "SwissGerman"),
    };

    private static Dictionary<string, string>? translations;

    internal static void Initialize(string? language)
    {
        var system = CultureInfo.CurrentUICulture;
        var code = language is null or "system" ? system.TwoLetterISOLanguageName : language;
        var choice = System.Array.Find(Languages, entry => entry.Code == code);
        var culture = choice.Code == "gsw" ? CultureInfo.GetCultureInfo("gsw-CH")
            : choice.Code == system.TwoLetterISOLanguageName ? system
            : CultureInfo.GetCultureInfo(choice.Code ?? "en");
        CultureInfo.DefaultThreadCurrentUICulture = culture;
        translations = null;
        if (choice.Catalog == null) return;
        using var stream = typeof(L10n).Assembly.GetManifestResourceStream($"Holm.{choice.Catalog}.json")
            ?? throw new InvalidDataException($"Missing language catalog: {choice.Catalog}");
        translations = JsonSerializer.Deserialize<Dictionary<string, string>>(stream);
    }

    internal static string Format(string template, params object?[] values) =>
        string.Format(CultureInfo.CurrentUICulture, T(template), values);

    internal static string T(string english) =>
        translations != null && translations.TryGetValue(english, out var translation) ? translation : english;
}


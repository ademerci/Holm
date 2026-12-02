using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Text.Json;

namespace Holm.App;

internal static class L10n
{
    private static Dictionary<string, string>? german;

    internal static void Initialize(string? language)
    {
        bool useGerman = language == "de" || (language != "en" && CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "de");
        CultureInfo.DefaultThreadCurrentUICulture = CultureInfo.GetCultureInfo(useGerman ? "de" : "en");
        if (useGerman)
        {
            using var stream = typeof(L10n).Assembly.GetManifestResourceStream("Holm.German.json")
                ?? throw new InvalidDataException("Missing German language catalog.");
            german = JsonSerializer.Deserialize<Dictionary<string, string>>(stream);
        }
    }

    internal static string Format(string template, params object?[] values) =>
        string.Format(CultureInfo.CurrentCulture, T(template), values);

    internal static string T(string english) =>
        german != null && german.TryGetValue(english, out var translation) ? translation : english;
}


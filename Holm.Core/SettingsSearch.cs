using System;
using System.Globalization;
using System.Linq;

namespace WinNotch;

/// <summary>The search in the Holm window's sidebar: every word typed must occur, in any order, whatever its case or accents.</summary>
public static class SettingsSearch
{
    const CompareOptions Loose = CompareOptions.IgnoreCase | CompareOptions.IgnoreNonSpace;
    static readonly CompareInfo Compare = CultureInfo.InvariantCulture.CompareInfo;

    static string[] Words(string query) => query.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);

    /// <summary>Whether each word of the query is in at least one of the texts; an empty query matches nothing.</summary>
    public static bool Matches(string query, params string?[] texts)
    {
        var words = Words(query);
        return words.Length > 0 && words.All(word => texts.Any(text => text != null && Compare.IndexOf(text, word, Loose) >= 0));
    }

    /// <summary>For each character of the text, whether it belongs to a word of the query.</summary>
    public static bool[] Marks(string query, string text)
    {
        var marks = new bool[text.Length];
        foreach (string word in Words(query))
        {
            int from = 0;
            while (from < text.Length)
            {
                int at = Compare.IndexOf(text.AsSpan(from), word, Loose, out int length);
                if (at < 0 || length == 0) break;
                Array.Fill(marks, true, from + at, length);
                from += at + length;
            }
        }
        return marks;
    }
}

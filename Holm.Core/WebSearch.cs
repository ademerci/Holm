using System;
using System.Linq;

namespace WinNotch;

/// <summary>
/// The search tool in the open notch: what you type goes to the search engine you picked, in your browser. Only the
/// words you search for leave this PC, and only when you press Enter.
/// </summary>
internal static class WebSearch
{
    public sealed record Engine(string Id, string Name, string Address);

    public static readonly Engine[] Engines =
    {
        new("google", "Google", "https://www.google.com/search?q="),
        new("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
        new("bing", "Bing", "https://www.bing.com/search?q="),
        new("ecosia", "Ecosia", "https://www.ecosia.org/search?q="),
        new("brave", "Brave", "https://search.brave.com/search?q="),
    };

    /// <summary>The engine with this id, or Google for one this version doesn't know.</summary>
    public static Engine Find(string? id) => Engines.FirstOrDefault(engine => engine.Id == id) ?? Engines[0];

    /// <summary>The address of the results page, or null when nothing was typed.</summary>
    public static string? Url(string? engineId, string? query)
    {
        string words = query?.Trim() ?? "";
        return words.Length == 0 ? null : Find(engineId).Address + Uri.EscapeDataString(words);
    }
}

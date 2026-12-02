namespace WinNotch.Tests;

public class WebSearchTests
{
    [Fact]
    public void Escapes_the_words_for_the_engine()
    {
        Assert.Equal("https://duckduckgo.com/?q=Konjunktur%20%26%20Zinsen%3F", WebSearch.Url("duckduckgo", "  Konjunktur & Zinsen? "));
        Assert.Equal("https://www.google.com/search?q=K%C3%B6ln%2B%23", WebSearch.Url("google", "Köln+#"));
    }

    [Fact]
    public void Unknown_engine_falls_back_to_google()
    {
        Assert.StartsWith("https://www.google.com/search?q=", WebSearch.Url("altavista", "x"));
        Assert.Equal("google", WebSearch.Find(null).Id);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("   ")]
    public void Nothing_typed_searches_nothing(string? query) => Assert.Null(WebSearch.Url("bing", query));
}

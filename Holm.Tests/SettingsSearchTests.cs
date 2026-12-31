namespace WinNotch.Tests;

public class SettingsSearchTests
{
    [Theory]
    [InlineData("MUS", true)]
    [InlineData("calls pause", true)] // any order
    [InlineData("resumes music", true)] // one word in the title, one in the help
    [InlineData("music weather", false)]
    [InlineData("  ", false)]
    public void Every_word_must_occur_in_the_title_or_the_help(string query, bool found) =>
        Assert.Equal(found, SettingsSearch.Matches(query, "Pause music during calls", "Resumes playback after the call."));

    [Fact]
    public void Accents_and_a_missing_help_do_not_matter()
    {
        Assert.True(SettingsSearch.Matches("meteo", "Météo", null));
        Assert.True(SettingsSearch.Matches("lautstarke", "Lautstärke", null));
    }

    [Fact]
    public void Marks_every_occurrence()
    {
        static string Marked(string query, string text) =>
            string.Concat(SettingsSearch.Marks(query, text).Zip(text, (on, c) => on ? c : '.'));

        Assert.Equal("Mus...mus..", Marked("mus", "Music music"));
        Assert.Equal("Météo...", Marked("meteo", "Météo 24"));
        Assert.Equal("........", Marked("beam", "Météo 24"));
    }
}

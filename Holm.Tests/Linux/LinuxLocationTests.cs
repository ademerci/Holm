using Holm.Platform.Linux;

namespace Holm.Tests.Linux;

public class LinuxLocationTests
{
    [Fact]
    public void Position_is_rounded_to_a_tenth_of_a_degree()
    {
        var place = LinuxLocationPlatform.Rounded(47.37689, 8.54169);
        Assert.Equal(("Approximate location", 47.4, 8.5), place);
    }

    [Theory]
    [InlineData(double.NaN, 8.5)]
    [InlineData(91, 8.5)]
    [InlineData(47.4, -181)]
    [InlineData(47.4, double.PositiveInfinity)]
    public void Impossible_positions_are_refused(double latitude, double longitude)
        => Assert.Null(LinuxLocationPlatform.Rounded(latitude, longitude));
}

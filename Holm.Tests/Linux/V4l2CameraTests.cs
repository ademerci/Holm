using Holm.Platform.Linux;

namespace Holm.Tests.Linux;

/// <summary>The camera's side of a video call on Linux: the kernel's ioctl numbers, the size chosen and YUYV's colours.</summary>
public class V4l2CameraTests
{
    [Fact]
    public void Ioctl_numbers_match_the_kernels()
    {
        // From videodev2.h on x86_64 and arm64.
        Assert.Equal((nuint)0x80685600, V4l2Camera.QueryCap);
        Assert.Equal((nuint)0xC0405602, V4l2Camera.EnumFormat);
        Assert.Equal((nuint)0xC0D05605, V4l2Camera.SetFormat);
        Assert.Equal((nuint)0xC0145608, V4l2Camera.RequestBuffers);
        Assert.Equal((nuint)0xC0585609, V4l2Camera.QueryBuffer);
        Assert.Equal((nuint)0xC058560F, V4l2Camera.QueueBuffer);
        Assert.Equal((nuint)0xC0585611, V4l2Camera.DequeueBuffer);
        Assert.Equal((nuint)0x40045612, V4l2Camera.StreamOn);
        Assert.Equal((nuint)0x40045613, V4l2Camera.StreamOff);
        Assert.Equal((nuint)0xC0CC5616, V4l2Camera.SetParm);
        Assert.Equal((nuint)0xC02C564A, V4l2Camera.EnumFrameSizes);
    }

    [Fact]
    public void The_largest_size_that_fits_is_chosen()
    {
        var sizes = new[] { (1280, 720), (640, 480), (320, 240), (640, 360), (1920, 1080) };

        Assert.Equal((640, 480), V4l2Camera.ChooseSize(sizes, 640, 480));
        Assert.Equal((320, 240), V4l2Camera.ChooseSize(sizes, 400, 300));
        Assert.Equal((320, 240), V4l2Camera.ChooseSize(sizes, 100, 100)); // none fits: the smallest
        Assert.Equal((640, 480), V4l2Camera.ChooseSize(Array.Empty<(int, int)>(), 640, 480)); // a range: ask for the call's size
    }

    [Fact]
    public void Yuyv_becomes_the_right_colours()
    {
        // White, black; then a red pair (Y 81, U 90, V 240 in BT.601).
        byte[] yuyv = { 235, 128, 16, 128, 81, 90, 81, 240 };
        var bgra = new byte[4 * 4];

        V4l2Camera.YuyvToBgra(yuyv, 4, 1, 8, bgra);

        Assert.Equal(new byte[] { 255, 255, 255, 255 }, bgra[0..4]);
        Assert.Equal(new byte[] { 0, 0, 0, 255 }, bgra[4..8]);
        Assert.InRange(bgra[8], 0, 5);     // blue
        Assert.InRange(bgra[9], 0, 5);     // green
        Assert.InRange(bgra[10], 250, 255); // red
        Assert.Equal(255, bgra[11]);
    }

    [Fact]
    public void Yuyv_rows_with_padding_are_read_by_their_stride()
    {
        byte[] yuyv = { 235, 128, 235, 128, 0, 0, 16, 128, 16, 128, 0, 0 }; // two rows of 2 pixels, 2 bytes of padding each
        var bgra = new byte[2 * 2 * 4];

        V4l2Camera.YuyvToBgra(yuyv, 2, 2, 6, bgra);

        Assert.All(bgra[0..8].Where((_, i) => i % 4 != 3), b => Assert.Equal(255, b));
        Assert.All(bgra[8..16].Where((_, i) => i % 4 != 3), b => Assert.Equal(0, b));
    }
}

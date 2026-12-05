using System;
using System.IO;
using System.Threading;
using WinNotch;
using Xunit;

namespace WinNotch.Tests;

public sealed class InstanceWakeTests
{
    [Fact]
    public void Signal_wakes_running_instance_multiple_times_and_stops_after_dispose()
    {
        string dir = Path.Combine(Path.GetTempPath(), "holm-wake-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            Assert.False(InstanceWake.Signal(dir));

            int count = 0;
            using var first = new ManualResetEventSlim();
            using var second = new ManualResetEventSlim();
            using (var listener = InstanceWake.Listen(dir, () =>
            {
                int n = Interlocked.Increment(ref count);
                if (n == 1) first.Set();
                else if (n == 2) second.Set();
            }))
            {
                Assert.NotNull(listener);

                Assert.True(InstanceWake.Signal(dir));
                Assert.True(first.Wait(TimeSpan.FromSeconds(3)), "First wake signal was not received.");

                Assert.True(InstanceWake.Signal(dir));
                Assert.True(second.Wait(TimeSpan.FromSeconds(3)), "Second wake signal was not received.");
            }

            Assert.Equal(2, count);
            Assert.False(InstanceWake.Signal(dir));
        }
        finally
        {
            try { Directory.Delete(dir, recursive: true); } catch { }
        }
    }

    [Fact]
    public void FolderTag_is_stable_and_differs_between_folders()
    {
        string a = Path.Combine(Path.GetTempPath(), "holm-tag-a");
        string b = Path.Combine(Path.GetTempPath(), "holm-tag-b");
        Assert.Equal(InstanceWake.FolderTag(a), InstanceWake.FolderTag(a + Path.DirectorySeparatorChar));
        Assert.NotEqual(InstanceWake.FolderTag(a), InstanceWake.FolderTag(b));
    }
}

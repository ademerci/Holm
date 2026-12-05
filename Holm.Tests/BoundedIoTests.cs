using System;
using System.IO;
using System.Net.Http;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using WinNotch;

namespace WinNotch.Tests;

public class BoundedIoTests
{
    [Fact]
    public async Task A_stream_with_no_length_is_capped_while_reading()
    {
        using var source = new UnknownLengthStream(1024);
        await Assert.ThrowsAsync<IOException>(() => BoundedIo.ReadAllBytesAsync(source, 100));
    }

    [Fact]
    public async Task A_declared_oversize_is_rejected_before_reading()
    {
        using var source = new MemoryStream(new byte[101]);
        await Assert.ThrowsAsync<IOException>(() => BoundedIo.ReadAllBytesAsync(source, 100));
    }

    [Fact]
    public async Task A_bounded_stream_is_read_completely()
    {
        using var source = new UnknownLengthStream(100);
        Assert.Equal(100, (await BoundedIo.ReadAllBytesAsync(source, 100)).Length);
    }

    [Fact]
    public async Task HttpContent_string_reading_enforces_byte_limit()
    {
        using var ok = new StringContent("hello", Encoding.UTF8);
        Assert.Equal("hello", await BoundedIo.ReadStringAsync(ok, 5));

        using var tooBig = new StringContent("hello!", Encoding.UTF8);
        await Assert.ThrowsAsync<IOException>(() => BoundedIo.ReadStringAsync(tooBig, 5));

        using var streamedTooBig = new StreamContent(new UnknownLengthStream(64));
        await Assert.ThrowsAsync<IOException>(() => BoundedIo.ReadStringAsync(streamedTooBig, 32));
    }

    [Fact]
    public async Task BoundedLineReader_reads_multiple_lines_strips_crlf_and_rejects_oversize_lines()
    {
        using var sr = new StringReader("first\r\nsecond\n\nlast");
        var reader = new BoundedLineReader(sr, maxChars: 10);
        Assert.Equal("first", await reader.ReadLineAsync(CancellationToken.None));
        Assert.Equal("second", await reader.ReadLineAsync(CancellationToken.None));
        Assert.Equal("", await reader.ReadLineAsync(CancellationToken.None));
        Assert.Equal("last", await reader.ReadLineAsync(CancellationToken.None));
        Assert.Null(await reader.ReadLineAsync(CancellationToken.None));

        using var huge = new StringReader(new string('a', 11) + "\n");
        var capped = new BoundedLineReader(huge, maxChars: 10);
        await Assert.ThrowsAsync<IOException>(() => capped.ReadLineAsync(CancellationToken.None));
    }

    sealed class UnknownLengthStream(int length) : Stream
    {
        readonly byte[] _bytes = new byte[length];
        int _position;
        public override bool CanRead => true;
        public override bool CanSeek => false;
        public override bool CanWrite => false;
        public override long Length => throw new NotSupportedException();
        public override long Position { get => _position; set => throw new NotSupportedException(); }
        public override int Read(byte[] buffer, int offset, int count)
        {
            if (_position == _bytes.Length) return 0;
            int n = Math.Min(count, _bytes.Length - _position);
            Array.Clear(buffer, offset, n);
            _position += n;
            return n;
        }
        public override void Flush() { }
        public override long Seek(long offset, SeekOrigin origin) => throw new NotSupportedException();
        public override void SetLength(long value) => throw new NotSupportedException();
        public override void Write(byte[] buffer, int offset, int count) => throw new NotSupportedException();
    }
}

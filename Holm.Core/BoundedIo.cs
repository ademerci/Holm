using System;
using System.IO;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch;

/// <summary>Reads an untrusted stream without trusting its declared length or buffering past a hard cap (HOLM-SEC-011).</summary>
internal static class BoundedIo
{
    public static async Task<byte[]> ReadAllBytesAsync(Stream source, long maximum, CancellationToken ct = default)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(maximum);
        if (source.CanSeek && source.Length > maximum) throw new IOException("The answer is too large.");
        using var memory = new MemoryStream();
        byte[] buffer = new byte[64 * 1024];
        while (true)
        {
            int read = await source.ReadAsync(buffer, ct).ConfigureAwait(false);
            if (read == 0) break;
            if (memory.Length + read > maximum) throw new IOException("The answer is too large.");
            memory.Write(buffer, 0, read);
        }
        return memory.ToArray();
    }

    /// <summary>The whole body of an HTTP answer as UTF-8 text, refused when it is (or claims to be) larger than <paramref name="maximum"/> bytes.</summary>
    public static async Task<string> ReadStringAsync(System.Net.Http.HttpContent content, long maximum, CancellationToken ct = default)
    {
        if (content.Headers.ContentLength > maximum) throw new IOException("The answer is too large.");
        await using var stream = await content.ReadAsStreamAsync(ct).ConfigureAwait(false);
        return Encoding.UTF8.GetString(await ReadAllBytesAsync(stream, maximum, ct).ConfigureAwait(false));
    }
}

/// <summary>
/// Reads lines like <see cref="StreamReader.ReadLineAsync(CancellationToken)"/>, but a line longer than the limit is an
/// error instead of growing the memory without end. Characters after a line ending stay buffered for the next line.
/// </summary>
internal sealed class BoundedLineReader
{
    readonly TextReader _reader;
    readonly int _maxChars;
    readonly char[] _buffer = new char[4096];
    readonly StringBuilder _line = new();
    int _position, _length;

    public BoundedLineReader(TextReader reader, int maxChars)
    {
        ArgumentNullException.ThrowIfNull(reader);
        ArgumentOutOfRangeException.ThrowIfNegative(maxChars);
        _reader = reader;
        _maxChars = maxChars;
    }

    /// <returns>The next line without its line ending, or null at the end of the stream.</returns>
    /// <exception cref="IOException">A line is longer than the limit.</exception>
    public async Task<string?> ReadLineAsync(CancellationToken ct)
    {
        _line.Clear();
        while (true)
        {
            if (_position == _length)
            {
                _position = 0;
                _length = await _reader.ReadAsync(_buffer.AsMemory(), ct).ConfigureAwait(false);
                if (_length == 0) return _line.Length == 0 ? null : Finish();
            }
            int newline = Array.IndexOf(_buffer, '\n', _position, _length - _position);
            int end = newline < 0 ? _length : newline;
            if (_line.Length + (end - _position) > _maxChars) throw new IOException("A line is too long.");
            _line.Append(_buffer, _position, end - _position);
            _position = newline < 0 ? _length : newline + 1;
            if (newline >= 0) return Finish();
        }
    }

    string Finish()
    {
        if (_line.Length > 0 && _line[^1] == '\r') _line.Length--;
        return _line.ToString();
    }
}

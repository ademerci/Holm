using System;
using System.Buffers.Binary;
using System.IO;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch.Sharing;

/// <summary>
/// Length-prefixed AES-256-GCM frames over any stream. Each direction has its own nonce prefix and
/// counter, so a nonce is never reused; a frame that was changed, dropped or replayed fails to decrypt.
/// One reader and one writer may use it at the same time.
/// </summary>
public sealed class SecureChannel : IAsyncDisposable, IDisposable
{
    public const int MaxPlaintext = 1 << 20;
    /// <summary>Hard cap well below AES-GCM's 2^64 counter limit to guarantee nonces can never wrap.</summary>
    public const ulong MaxFrameCounter = 1UL << 48;
    const int TagSize = 16;

    readonly Stream _stream;
    readonly AesGcm _aes;
    readonly SemaphoreSlim _sendLock = new(1, 1);
    readonly SemaphoreSlim _receiveLock = new(1, 1);
    readonly uint _sendDirection, _receiveDirection;
    ulong _sent, _received;
    int _disposed;
    volatile bool _sendBroken, _receiveBroken;
    byte[]? _bufferedReceive;

    /// <summary>
    /// Optional 6-digit Short Authentication String (SAS) derived from the handshake transcript for
    /// unauthenticated LAN connections so both sides can verify the channel out-of-band.
    /// </summary>
    public string? VerificationCode { get; }

    /// <summary>Whether the peer's identity was cryptographically authenticated during channel setup.</summary>
    public bool IsAuthenticated { get; }

    /// <param name="initiator">The side that starts the conversation (the sender); the other side passes false.</param>
    public SecureChannel(Stream stream, byte[] key, bool initiator, string? verificationCode = null, bool authenticated = true)
    {
        if (key.Length != 32) throw new ArgumentException("Keys are 32 bytes.", nameof(key));
        _stream = stream;
        _aes = new AesGcm(key, TagSize);
        (_sendDirection, _receiveDirection) = initiator ? (1u, 2u) : (2u, 1u);
        VerificationCode = verificationCode;
        IsAuthenticated = authenticated;
    }

    public async Task SendAsync(ReadOnlyMemory<byte> plaintext, CancellationToken ct)
    {
        if (plaintext.Length > MaxPlaintext) throw new ArgumentException("Frame too large.", nameof(plaintext));
        await _sendLock.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            ct.ThrowIfCancellationRequested();
            ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
            if (_sendBroken) throw new IOException("Channel closed after an earlier error.");
            if (_sent >= MaxFrameCounter)
            {
                _sendBroken = true;
                throw new InvalidOperationException("Channel frame counter exhausted.");
            }
            var frame = new byte[4 + plaintext.Length + TagSize];
            BinaryPrimitives.WriteInt32BigEndian(frame, plaintext.Length + TagSize);
            ulong counter = _sent++;
            try
            {
                EncryptFrame(_sendDirection, counter, plaintext.Span, frame.AsSpan(4, plaintext.Length), frame.AsSpan(4 + plaintext.Length, TagSize));
                await _stream.WriteAsync(frame, ct).ConfigureAwait(false);
                await _stream.FlushAsync(ct).ConfigureAwait(false);
            }
            catch
            {
                _sendBroken = true;
                throw;
            }
        }
        finally
        {
            try { _sendLock.Release(); } catch (ObjectDisposedException) { }
        }
    }

    /// <exception cref="EndOfStreamException">The other side hung up.</exception>
    /// <exception cref="AuthenticationTagMismatchException">Wrong key, or the data was tampered with.</exception>
    public async Task<byte[]> ReceiveAsync(CancellationToken ct)
    {
        await _receiveLock.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            return await ReceiveUnlockedAsync(ct).ConfigureAwait(false);
        }
        finally
        {
            try { _receiveLock.Release(); } catch (ObjectDisposedException) { }
        }
    }

    /// <summary>
    /// Reads one frame now and hands it out again on the next <see cref="ReceiveAsync"/>. Nearby uses this to check
    /// an Offer before it takes its single transfer slot; the handler still sees the unchanged conversation.
    /// </summary>
    internal async Task<byte[]> ReceiveAndBufferAsync(CancellationToken ct)
    {
        await _receiveLock.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_bufferedReceive is { } buffered) return buffered;
            byte[] frame = await ReceiveUnlockedAsync(ct).ConfigureAwait(false);
            _bufferedReceive = frame;
            return frame;
        }
        finally
        {
            try { _receiveLock.Release(); } catch (ObjectDisposedException) { }
        }
    }

    async Task<byte[]> ReceiveUnlockedAsync(CancellationToken ct)
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        if (_receiveBroken) throw new IOException("Channel closed after an earlier error.");
        if (_bufferedReceive is { } buffered)
        {
            _bufferedReceive = null;
            return buffered;
        }
        if (_received >= MaxFrameCounter)
        {
            _receiveBroken = true;
            _sendBroken = true;
            throw new InvalidOperationException("Channel frame counter exhausted.");
        }
        try
        {
            var header = new byte[4];
            await _stream.ReadExactlyAsync(header, ct).ConfigureAwait(false);
            int length = BinaryPrimitives.ReadInt32BigEndian(header);
            if (length < TagSize || length > MaxPlaintext + TagSize) throw new InvalidDataException("Bad frame length.");
            var data = new byte[length];
            await _stream.ReadExactlyAsync(data, ct).ConfigureAwait(false);
            var plaintext = new byte[length - TagSize];
            DecryptFrame(_receiveDirection, _received++, data.AsSpan(0, length - TagSize), data.AsSpan(length - TagSize), plaintext);
            return plaintext;
        }
        catch (Exception ex) when (ex is InvalidDataException or CryptographicException)
        {
            // Framing corruption or authentication failure closes both directions permanently.
            _receiveBroken = true;
            _sendBroken = true;
            throw;
        }
        catch
        {
            // Partial reads or cancellations can desynchronize framing on the receive side.
            _receiveBroken = true;
            throw;
        }
    }

    void EncryptFrame(uint direction, ulong counter, ReadOnlySpan<byte> plaintext, Span<byte> ciphertext, Span<byte> tag)
    {
        Span<byte> nonce = stackalloc byte[12];
        BinaryPrimitives.WriteUInt32BigEndian(nonce, direction);
        BinaryPrimitives.WriteUInt64BigEndian(nonce[4..], counter);
        _aes.Encrypt(nonce, plaintext, ciphertext, tag);
    }

    void DecryptFrame(uint direction, ulong counter, ReadOnlySpan<byte> ciphertext, ReadOnlySpan<byte> tag, Span<byte> plaintext)
    {
        Span<byte> nonce = stackalloc byte[12];
        BinaryPrimitives.WriteUInt32BigEndian(nonce, direction);
        BinaryPrimitives.WriteUInt64BigEndian(nonce[4..], counter);
        _aes.Decrypt(nonce, ciphertext, tag, plaintext);
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
        _sendBroken = true;
        _receiveBroken = true;
        _aes.Dispose();
        _stream.Dispose();
        _sendLock.Dispose();
        _receiveLock.Dispose();
    }

    public ValueTask DisposeAsync()
    {
        Dispose();
        return ValueTask.CompletedTask;
    }
}

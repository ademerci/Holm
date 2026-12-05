using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using System.Security.Cryptography;

namespace WinNotch.Tests;

public class ErrorCodesTests
{
    [Fact]
    public void Each_kind_of_failure_has_its_own_code()
    {
        Assert.Equal(ErrorCodes.PartnerNoShow, ErrorCodes.Of(new OperationCanceledException()).Code);
        Assert.Equal(ErrorCodes.PartnerNoShow, ErrorCodes.Of(new TimeoutException()).Code);
        Assert.Equal(ErrorCodes.RelayUnreachable, ErrorCodes.Of(new SocketException((int)SocketError.HostNotFound)).Code);
        Assert.Equal(ErrorCodes.Dropped, ErrorCodes.Of(new SocketException((int)SocketError.ConnectionReset)).Code);
        Assert.Equal(ErrorCodes.Dropped, ErrorCodes.Of(new EndOfStreamException()).Code);
        Assert.Equal(ErrorCodes.Dropped, ErrorCodes.Of(new IOException("broken pipe")).Code);
        Assert.Equal(ErrorCodes.Crypto, ErrorCodes.Of(new AuthenticationTagMismatchException()).Code);
        Assert.Equal(ErrorCodes.Protocol, ErrorCodes.Of(new InvalidDataException()).Code);
        Assert.Equal(ErrorCodes.LocalFile, ErrorCodes.Of(new UnauthorizedAccessException()).Code);
        Assert.Equal(ErrorCodes.LocalFile, ErrorCodes.Of(new IOException("full", unchecked((int)0x80070070))).Code);
        Assert.Equal(ErrorCodes.RelayUnreachable, ErrorCodes.Of(new IOException("wrapped", new SocketException((int)SocketError.TimedOut))).Code);
        Assert.Equal(ErrorCodes.Unknown, ErrorCodes.Of(new InvalidOperationException()).Code);
    }

    [Fact]
    public void An_inbox_refusal_names_its_HTTP_status()
    {
        var (code, reason) = ErrorCodes.Of(new IOException("relay.holmnotch.ch refused the note (429)"));
        Assert.Equal(ErrorCodes.InboxFailed, code);
        Assert.Contains("429", reason);
        Assert.StartsWith("Error HM-I01 · ", ErrorCodes.Describe(new IOException("x refused the note (503)")));

        var http = ErrorCodes.Of(new HttpRequestException("rate limited", null, HttpStatusCode.TooManyRequests));
        Assert.Equal(ErrorCodes.InboxFailed, http.Code);
        Assert.Contains("429", http.Reason);
    }
}

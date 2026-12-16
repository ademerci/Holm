using System;
using System.Threading;
using System.Threading.Tasks;
using Holm.Platform;
using Tmds.DBus.Protocol;

namespace Holm.Platform.Linux;

/// <summary>
/// One approximate location for the weather, asked once from GeoClue2 at city accuracy over the system bus. The
/// desktop may ask the user first; without GeoClue, or when it is refused, there is no location and the weather asks
/// for a place instead. Only the rounded position leaves this class.
/// </summary>
public sealed class LinuxLocationPlatform : ILocationPlatform
{
    const string Service = "org.freedesktop.GeoClue2";
    const string ClientInterface = "org.freedesktop.GeoClue2.Client";
    const uint CityAccuracy = 4;
    static readonly TimeSpan Wait = TimeSpan.FromSeconds(15);

    readonly Bus _bus;

    public LinuxLocationPlatform() : this(Bus.System) { }
    internal LinuxLocationPlatform(Bus bus) => _bus = bus;

    public bool IsSupported => true;

    public async Task<(string Label, double Latitude, double Longitude)?> TryGetApproximateAsync(CancellationToken cancel)
    {
        string? client = await _bus.CallAsync(Service, "/org/freedesktop/GeoClue2/Manager", "org.freedesktop.GeoClue2.Manager", "GetClient",
            static (Message m, object? _) => m.GetBodyReader().ReadObjectPathAsString()).ConfigureAwait(false);
        if (client is not { Length: > 1 }) return null;
        try
        {
            await _bus.SetAsync(Service, client, ClientInterface, "DesktopId", VariantValue.String("holm")).ConfigureAwait(false);
            await _bus.SetAsync(Service, client, ClientInterface, "RequestedAccuracyLevel", VariantValue.UInt32(CityAccuracy)).ConfigureAwait(false);
            if (!await _bus.CallAsync(Service, client, ClientInterface, "Start").ConfigureAwait(false)) return null;

            // shortcut: polls the Location property twice a second instead of watching LocationUpdated; fine for a one-time lookup.
            var deadline = DateTime.UtcNow + Wait;
            while (DateTime.UtcNow < deadline)
            {
                if (await _bus.GetAsync(Service, client, ClientInterface, "Location").ConfigureAwait(false) is { Type: VariantValueType.ObjectPath } value
                    && value.GetObjectPathAsString() is { Length: > 1 } location)
                {
                    var props = await _bus.GetAllAsync(Service, location, "org.freedesktop.GeoClue2.Location").ConfigureAwait(false);
                    if (props.TryGetValue("Latitude", out var lat) && props.TryGetValue("Longitude", out var lon)
                        && lat.Type == VariantValueType.Double && lon.Type == VariantValueType.Double)
                        return Rounded(lat.GetDouble(), lon.GetDouble());
                    return null;
                }
                await Task.Delay(500, cancel).ConfigureAwait(false);
            }
            return null;
        }
        catch (OperationCanceledException) { return null; }
        finally
        {
            _ = _bus.CallAsync(Service, client, ClientInterface, "Stop");
        }
    }

    /// <summary>Rounded to 0.1° (about 10 km) like the Windows backend, and refused when it isn't a place on Earth.</summary>
    internal static (string Label, double Latitude, double Longitude)? Rounded(double latitude, double longitude)
    {
        if (!double.IsFinite(latitude) || !double.IsFinite(longitude) || Math.Abs(latitude) > 90 || Math.Abs(longitude) > 180) return null;
        return ("Approximate location", Math.Round(latitude, 1), Math.Round(longitude, 1));
    }
}

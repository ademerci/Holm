using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;

namespace Holm.App.Controls;

internal static class WinterArt
{
    public static readonly Geometry Snowflake = Geometry.Parse(
        "M8,1 V15 M1.94,4.5 L14.06,11.5 M1.94,11.5 L14.06,4.5 " +
        "M5.7,2.6 L8,4.9 L10.3,2.6 M5.7,13.4 L8,11.1 L10.3,13.4 " +
        "M1.8,7.4 L4.65,6.65 L3.9,3.8 M12.1,12.2 L11.35,9.35 L14.2,8.6 " +
        "M1.8,8.6 L4.65,9.35 L3.9,12.2 M12.1,3.8 L11.35,6.65 L14.2,7.4");

    public static readonly IBrush Warm = Look.Pick(
        Look.Brush(Look.Current.IsDark ? 0xFFFFCB88 : 0xFF9A4A16),
        Look.Brush(Look.Current.IsDark ? 0xFFFFC17A : 0xFFA14A19));
    public static readonly IBrush Glow = Look.Brush(Look.Current.IsDark ? 0x42FFBB6Du : 0x30C47120u);
    public static readonly IBrush Ice = Look.Brush(Look.Current.IsDark ? 0xFFC5E9F7 : 0xFF286783);
    public static readonly IBrush Cranberry = Look.Brush(Look.Current.IsDark ? 0xFFED777C : 0xFFA02746);
    public static readonly IBrush Evergreen = Look.Brush(Look.Current.IsDark ? 0xFF88CAA9 : 0xFF2B6D5A);
    public static readonly IBrush Ribbon = Look.VerticalGradient(Look.Current.IsDark
        ? new[] { (0xFFFFB58Bu, 0d), (0xFFDA5D65u, 0.55), (0xFFA8425Eu, 1d) }
        : new[] { (0xFFC95C66u, 0d), (0xFFA63853u, 0.55), (0xFF832F48u, 1d) });

    public static Color IcyAccent(Color cover)
    {
        var ice = ((ISolidColorBrush)Ice).Color;
        return Color.FromRgb((byte)(cover.R * 0.35 + ice.R * 0.65), (byte)(cover.G * 0.35 + ice.G * 0.65),
            (byte)(cover.B * 0.35 + ice.B * 0.65));
    }
}

internal sealed class WinterVillage : Control
{
    static readonly (double X, double Width, double Height)[] Houses =
        { (4, 13, 7), (22, 16, 12), (42, 13, 9), (61, 16, 11), (83, 12, 7), (101, 14, 10) };
    static readonly Pen Roof = new(Look.InkA(0x90), 1, lineCap: PenLineCap.Round);
    static readonly Pen Ground = new(Look.InkA(0x38), 1);

    public WinterVillage()
    {
        Width = 120;
        Height = 22;
        Margin = new Thickness(0, 3, 0, 0);
        IsHitTestVisible = false;
        IsVisible = false;
    }

    public override void Render(DrawingContext dc)
    {
        double y = Bounds.Height - 2;
        dc.DrawLine(Ground, new Point(1, y), new Point(119, y));
        foreach (var (x, width, height) in Houses)
        {
            double roofY = y - height;
            dc.FillRectangle(Look.InkA(0x23), new Rect(x, roofY, width, height));
            dc.DrawLine(Roof, new Point(x - 2, roofY + 1), new Point(x + width / 2, roofY - 5));
            dc.DrawLine(Roof, new Point(x + width / 2, roofY - 5), new Point(x + width + 2, roofY + 1));
            dc.FillRectangle(WinterArt.Warm, new Rect(x + width * 0.25, roofY + 2, 2.5, 3));
            dc.FillRectangle(WinterArt.Warm, new Rect(x + width * 0.60, roofY + 2, 2.5, 3));
        }
    }
}

internal sealed class SantaHat : Control
{
    static readonly IBrush Felt = Look.VerticalGradient((0xFFFF4B4D, 0), (0xFFD9203D, 0.58), (0xFF990D2B, 1));
    static readonly IBrush Fold = Look.Brush(0x85A20D30);
    static readonly IBrush Sheen = Look.Brush(0x55FF9794);
    static readonly IBrush Fur = Look.VerticalGradient((0xFFFFFEF8, 0), (0xFFF7F0EB, 0.55), (0xFFD7CAD0, 1));
    static readonly Geometry Crown = Geometry.Parse(
        "M3,16 C5,12 8,7 14,4 C20,1 27,-0.5 32,3.6 C36,7 35,14 37,20 L32,21 " +
        "C30,17 30,12 27,11 C26,14 27,16 27,18 C19,16 11,16 3,16Z");
    static readonly Geometry CrownFold = Geometry.Parse(
        "M32,20 C30,17 29,13 27,11 C24,8 21,9 19,10 C23,10 25,12 25,16 L27,18 C27,15 26,13 27,11 C30,12 30,18 32,20Z");
    static readonly Geometry CrownSheen = Geometry.Parse("M7,12 C12,6 19,2.7 25,2.8 C19,3.5 13,7 10,12Z");
    static readonly Geometry Brim = Geometry.Parse(
        "M3.4,13.6 C10,12.3 21,12.6 26.7,14.1 C28.8,14.7 29.7,16.1 29.4,18.2 " +
        "C29.1,20.1 28,21 26,21 C20,20.7 10,20.5 3,21 C0.7,21 0.1,19.6 0.6,17.5 C0.9,15.7 1.7,14.2 3.4,13.6Z");

    public override void Render(DrawingContext dc) => Draw(dc, new Rect(Bounds.Size));

    public static void Draw(DrawingContext dc, Rect bounds)
    {
        using var fit = dc.PushTransform(Matrix.CreateScale(bounds.Width / 38, bounds.Height / 25)
            * Matrix.CreateTranslation(bounds.X, bounds.Y));
        dc.DrawGeometry(Felt, null, Crown);
        dc.DrawGeometry(Fold, null, CrownFold);
        dc.DrawGeometry(Sheen, null, CrownSheen);
        dc.DrawGeometry(Fur, null, Brim);
        dc.DrawEllipse(Fur, null, new Point(34.2, 21), 3.8, 3.25);
    }
}

internal sealed class WinterCandle : Control
{
    static readonly Geometry Flame = Geometry.Parse("M7,0 C7,3 10,4 10,6 C10,10 4,10 4,6 C4,4 6,3 7,0Z");

    public override void Render(DrawingContext dc)
    {
        dc.DrawEllipse(WinterArt.Glow, null, new Point(7, 6), 6, 5);
        dc.DrawGeometry(WinterArt.Warm, null, Flame);
        dc.DrawRectangle(WinterArt.Ice, null, new Rect(4.5, 9, 5, 6), 1, 1);
    }
}

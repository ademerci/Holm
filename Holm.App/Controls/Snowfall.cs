using System;
using System.Diagnostics;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Threading;
using WinNotch;

namespace Holm.App.Controls;

internal readonly record struct WinterScene(int Flakes, bool Animate, bool SnowTrim, bool Lights, bool Sleigh, bool Sparkle)
{
    public bool Visible => Flakes > 0 || SnowTrim || Lights || Sleigh || Sparkle;
    public bool Moving => Animate && (Flakes > 0 || Sleigh || Sparkle);
}

/// <summary>Seasonal decorations drawn behind the controls on the notch or the Settings window.</summary>
internal sealed class Snowfall : Control
{
    const double EdgePadding = 18;
    const double VerticalPadding = 4;

    struct Flake
    {
        public double X, Y, Speed, Phase, Radius;
    }

    readonly Flake[] _flakes = new Flake[Winter.MaxFlakes];
    static readonly IBrush SmallFlake = Look.InkA(0x38), NearFlake = Look.InkA(0x59), SnowEdge = Look.InkA(0xB5);
    static readonly Pen Crystal = new(Look.InkA(0x69), 0.85, lineCap: PenLineCap.Round);
    static readonly Pen WarmLine = new(WinterArt.Warm, 1, lineCap: PenLineCap.Round);
    static readonly Geometry SnowTrim = Geometry.Parse("M0,0 L0,-3 C5,-3 7,-5 12,-4 C16,-3 18,-2 22,-3 C28,-5 32,-5 38,-3 C44,-1 47,-2 52,-3 C58,-5 61,-4 67,-3 C73,-2 75,-5 81,-5 C86,-5 89,-2 93,-3 C96,-4 98,-4 100,-3 L100,0Z");
    static readonly Geometry SleighBody = Geometry.Parse("M4,7 C7,10 16,12 24,11 L27,5 L31,5 L29,13 C28,16 25,16 20,16 L10,16 C6,16 4,13 4,7Z");
    static readonly Geometry SleighRunner = Geometry.Parse("M5,17 C5,20 8,21 12,21 L29,21 C32,21 34,19 34,17 M12,16 L12,21 M24,16 L24,21");
    readonly DispatcherTimer _frame = new(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(33) };
    WinterScene _scene;
    long _lastFrame;
    double _sleighAge, _sparkleAge;

    public Snowfall()
    {
        IsHitTestVisible = false;
        IsVisible = false;
        var random = Random.Shared;
        for (int i = 0; i < _flakes.Length; i++)
        {
            _flakes[i] = new Flake
            {
                X = (i + random.NextDouble()) / _flakes.Length,
                Y = random.NextDouble(),
                Speed = 14 + 19 * random.NextDouble(),
                Phase = random.NextDouble() * Math.Tau,
                Radius = 0.7 + 1.15 * random.NextDouble(),
            };
        }
        _frame.Tick += (_, _) => Advance();
    }

    internal WinterScene Scene => _scene;
    internal double CornerRadius { get; init; }
    internal double LightInset { get; init; } = 16;
    internal bool FullWidthLights { get; init; }

    public void SetScene(WinterScene scene)
    {
        if (_scene == scene) return;
        if (!scene.Sleigh || !_scene.Sleigh) _sleighAge = 0;
        if (!scene.Sparkle || !_scene.Sparkle) _sparkleAge = 0;
        _scene = scene;
        IsVisible = scene.Visible;
        if (scene.Moving && !_frame.IsEnabled)
        {
            _lastFrame = Stopwatch.GetTimestamp();
            _frame.Start();
        }
        else if (!scene.Moving) _frame.Stop();
        InvalidateVisual();
    }

    void Advance()
    {
        long now = Stopwatch.GetTimestamp();
        double elapsed = Stopwatch.GetElapsedTime(_lastFrame, now).TotalSeconds;
        double seconds = Math.Min(elapsed, 0.1);
        _lastFrame = now;
        double travel = Bounds.Height + 2 * VerticalPadding;
        foreach (ref var flake in _flakes.AsSpan(0, _scene.Flakes))
        {
            flake.Y = (flake.Y + flake.Speed * seconds / travel) % 1;
            flake.Phase = (flake.Phase + flake.Speed * seconds / 28) % Math.Tau;
        }
        if (_scene.Sleigh) _sleighAge += elapsed;
        if (_scene.Sparkle) _sparkleAge += elapsed;
        InvalidateVisual();
    }

    public override void Render(DrawingContext dc)
    {
        double width = Bounds.Width, height = Bounds.Height;
        if (width <= 2 * EdgePadding || height <= 0) return;
        using var clip = dc.PushClip(new RoundedRect(new Rect(Bounds.Size), CornerRadius));
        if (_scene.SnowTrim) DrawSnowTrim(dc, width, height);
        DrawFlakes(dc, width, height);
        if (_scene.Lights) DrawLights(dc, width);
        if (_scene.Sleigh) DrawSleigh(dc, width);
        if (_scene.Sparkle) DrawSparkle(dc, width, height);
    }

    void DrawFlakes(DrawingContext dc, double width, double height)
    {
        double travel = height + 2 * VerticalPadding;
        for (int i = 0; i < _scene.Flakes; i++)
        {
            var flake = _flakes[i];
            // Space light snow across the whole notch as evenly as heavy snow.
            double x = EdgePadding + flake.X * _flakes.Length / _scene.Flakes * (width - 2 * EdgePadding)
                + Math.Sin(flake.Phase) * (3 + flake.Radius * 3);
            var center = new Point(x, flake.Y * travel - VerticalPadding);
            if (i % 6 != 0)
            {
                dc.DrawEllipse(flake.Radius < 1.2 ? SmallFlake : NearFlake, null, center, flake.Radius, flake.Radius);
                continue;
            }

            double radius = 2.7 + flake.Radius * 0.4;
            for (int spoke = 0; spoke < 3; spoke++)
            {
                double angle = flake.Phase * 0.5 + spoke * Math.PI / 3;
                var arm = new Vector(Math.Cos(angle) * radius, Math.Sin(angle) * radius);
                dc.DrawLine(Crystal, center - arm, center + arm);
            }
        }
    }

    static void DrawSnowTrim(DrawingContext dc, double width, double height)
    {
        using var atBottom = dc.PushTransform(Matrix.CreateScale(width / 100, 1) * Matrix.CreateTranslation(0, height));
        dc.DrawGeometry(SnowEdge, null, SnowTrim);
    }

    void DrawLights(DrawingContext dc, double width)
    {
        if (FullWidthLights)
        {
            double span = width - 2 * LightInset;
            int loops = Math.Max(1, (int)Math.Round(span / 84));
            DrawLightStrand(dc, LightInset, width - LightInset, loops, gapsPerLoop: 6);
            return;
        }

        DrawLightStrand(dc, LightInset, LightInset + 40, loops: 1, gapsPerLoop: 4);
        DrawLightStrand(dc, width - LightInset, width - LightInset - 40, loops: 1, gapsPerLoop: 4);
    }

    static void DrawLightStrand(DrawingContext dc, double start, double end, int loops, int gapsPerLoop)
    {
        int gaps = loops * gapsPerLoop;
        double spacing = (end - start) / gaps;
        var cordOffset = new Vector(0, 2.5);
        var previousCord = new Point(start, 7) - cordOffset;
        for (int i = 0; i <= gaps; i++)
        {
            double sag = 3 * Math.Sin(i % gapsPerLoop * Math.PI / gapsPerLoop);
            var bulb = new Point(start + i * spacing, 7 + sag);
            var cord = bulb - cordOffset;
            if (i > 0) dc.DrawLine(WarmLine, previousCord, cord);
            dc.DrawEllipse(WinterArt.Glow, null, bulb, 4.5, 5);
            dc.DrawEllipse(WinterArt.Warm, null, bulb, 1.6, 1.8 + i % 2 * 0.4);
            previousCord = cord;
        }
    }

    void DrawSleigh(DrawingContext dc, double width)
    {
        double t = Math.Clamp(_sleighAge / 6, 0, 1);
        double x = _scene.Animate ? -40 + t * (width + 40) : width * 0.72;
        using var translated = dc.PushTransform(Matrix.CreateTranslation(x, 2 + 4 * Math.Sin(t * Math.PI)));
        dc.DrawGeometry(WinterArt.Cranberry, null, SleighBody);
        dc.DrawGeometry(null, WarmLine, SleighRunner);
        dc.DrawRectangle(WinterArt.Evergreen, null, new Rect(9, 4, 7, 7), 1, 1);
        dc.DrawRectangle(WinterArt.Warm, null, new Rect(17, 6, 6, 6), 1, 1);
        Star(dc, new Point(0, 10), 2.5, WarmLine);
    }

    void DrawSparkle(DrawingContext dc, double width, double height)
    {
        for (int i = 0; i < 8; i++)
        {
            double radius = _scene.Animate ? 2.5 + 1.3 * Math.Sin(_sparkleAge * 4 + i * 1.7) : 3.1;
            double x = i % 2 == 0 ? 16 + i * 4 : width - 16 - i * 4;
            double y = 17 + (height - 28) * ((i * 3 % 8) / 8d);
            Star(dc, new Point(x, y), radius, i % 2 == 0 ? WarmLine : Crystal);
        }
    }

    static void Star(DrawingContext dc, Point center, double radius, Pen pen)
    {
        var width = new Vector(radius, 0);
        var height = new Vector(0, radius);
        dc.DrawLine(pen, center - width, center + width);
        dc.DrawLine(pen, center - height, center + height);
    }
}

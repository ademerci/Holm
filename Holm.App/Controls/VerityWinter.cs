using System;
using System.Collections.Generic;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;

namespace Holm.App.Controls;

internal sealed class VerityWinter : Control
{
    readonly List<(Point At, double Age)> _prints = new(6);
    double? _lastPrint;
    Point _throwStart;
    double _throwDirection, _ballAge = 1;

    public VerityWinter() => IsHitTestVisible = false;

    public void Toss(double x, double y, double width)
    {
        _throwStart = new Point(x, y);
        _throwDirection = x < width / 2 ? 1 : -1;
        _ballAge = 0;
        InvalidateVisual();
    }

    public void Advance(double seconds, double x, double floor, bool grounded, bool prints, bool snowball)
    {
        bool repaint = _prints.Count != 0 || _ballAge < 1;
        if (!snowball) _ballAge = 1;
        else _ballAge += seconds;

        if (!prints)
        {
            _prints.Clear();
            _lastPrint = null;
        }
        else
        {
            for (int i = _prints.Count - 1; i >= 0; i--)
            {
                var (at, age) = _prints[i];
                if (age + seconds >= 1.6) _prints.RemoveAt(i);
                else _prints[i] = (at, age + seconds);
            }

            if (grounded && _lastPrint is { } last && Math.Abs(x - last) >= 8)
            {
                if (_prints.Count == 6) _prints.RemoveAt(0);
                _prints.Add((new Point(last, floor - 2 - _prints.Count % 2 * 3), 0));
                repaint = true;
                _lastPrint = x;
            }
            else if (grounded) _lastPrint ??= x;
        }
        if (repaint) InvalidateVisual();
    }

    public void Clear()
    {
        if (_prints.Count != 0 || _ballAge < 1) InvalidateVisual();
        _prints.Clear();
        _lastPrint = null;
        _ballAge = 1;
    }

    public override void Render(DrawingContext dc)
    {
        foreach (var (at, age) in _prints)
        {
            using var fade = dc.PushOpacity((1 - age / 1.6) * 0.65);
            dc.DrawEllipse(WinterArt.Ice, null, at, 1.6, 1.2);
            for (int toe = -1; toe <= 1; toe++)
                dc.DrawEllipse(WinterArt.Ice, null, at + new Vector(toe * 1.55, -2.2 + Math.Abs(toe) * 0.5), 0.6, 0.7);
        }
        if (_ballAge < 0.75)
        {
            double t = _ballAge / 0.75;
            var at = _throwStart + new Vector(t * _throwDirection * Math.Min(64, Bounds.Width / 2), -Math.Sin(t * Math.PI) * 17 + t * 12);
            dc.DrawEllipse(WinterArt.Ice, null, at, 3.1, 3.1);
            dc.DrawEllipse(WinterArt.Glow, null, at + new Vector(-0.7, -0.8), 1, 1);
        }
    }
}

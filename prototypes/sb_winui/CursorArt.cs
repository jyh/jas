namespace SbWinUi;

/// <summary>
/// The cursors that Windows has no stock shape for, drawn as lines and filled
/// outlines: the arrows are the web's (`HOLLOW_ARROW_CSS`), the glass and the
/// hands are what a browser shows for `zoom-in`, `grab` and `grabbing`. Pure, so
/// that the desktop-less runner can look at the pixels.
/// </summary>
internal static class CursorArt
{
    /// <summary>The side of the square that the arts are drawn in, and of their bitmap at a scale of 1.</summary>
    internal const int Side = 32;

    /// <summary>A line through the points, `Width` wide with round ends; closed and filled where `Fill` is set. Colours are 0 (black) and 255 (white).</summary>
    private sealed record Stroke((double X, double Y)[] Points, double Width, byte Ink, byte? Fill = null);

    internal sealed record Art(int HotX, int HotY, byte[] Bgra, int Pixels);

    private static readonly (double, double)[] Arrow = [(1.5, 1.5), (1.5, 15), (5, 11.5), (7.5, 17), (10, 16), (7.5, 11), (13, 11)];

    private static IEnumerable<Stroke> Lines(double width, byte ink, params (double, double)[][] lines) => lines.Select(l => new Stroke(l, width, ink));

    /// <summary>Black lines with a white rim, which are seen on any ground.</summary>
    private static IEnumerable<Stroke> Rimmed(double width, params (double, double)[][] lines) => Lines(width + 2, 255, lines).Concat(Lines(width, 0, lines));

    private static IEnumerable<Stroke> Glass(bool plus)
    {
        var round = Enumerable.Range(0, 33).Select(i => (9 + 6 * Math.Cos(i * Math.PI / 16), 9 + 6 * Math.Sin(i * Math.PI / 16))).ToArray();
        (double, double)[] handle = [(13.5, 13.5), (19, 19)], across = [(6.5, 9), (11.5, 9)], down = [(9, 6.5), (9, 11.5)];
        return [new Stroke(round, 3.5, 255, 255), .. Rimmed(2.5, handle), new Stroke(round, 1.5, 0, 255), .. Lines(1.5, 0, plus ? [across, down] : [across])];
    }

    /// <summary>Four fingers and a thumb round a palm: black, and smaller in white on it.</summary>
    private static IEnumerable<Stroke> Hand(params (double, double)[][] fingers)
    {
        (double, double)[] palm = [(7, 11), (15, 11.5), (15, 15), (13, 18), (8.5, 18), (6, 14.5)];
        foreach (var f in fingers) { yield return new Stroke(f, 4.2, 0); }
        yield return new Stroke(palm, 3.4, 0, 0);
        foreach (var f in fingers) { yield return new Stroke(f, 2, 255); }
        yield return new Stroke(palm, 1, 255, 255);
    }

    private static (int HotX, int HotY, IEnumerable<Stroke> Lines)? Of(string name) => name switch
    {
        "hollow_arrow" => (1, 1, [new Stroke(Arrow, 1.5, 0, 255)]),
        "hollow_arrow_plus" or "copy" => (1, 1, [new Stroke(Arrow, 1.5, 0, 255), .. Rimmed(1.5, [(16, 3), (16, 9)], [(13, 6), (19, 6)])]),
        "zoom_in" => (9, 9, Glass(plus: true)),
        "zoom_out" => (9, 9, Glass(plus: false)),
        "open_hand" => (10, 10, Hand([(7.2, 11), (6.4, 5)], [(10, 10.5), (9.8, 3.4)], [(12.7, 10.5), (13.2, 4.2)], [(15, 12), (16.4, 7.2)], [(7, 15), (3, 11.4)])),
        "grabbing" => (10, 10, Hand([(7.2, 11), (7, 9)], [(9.9, 10.5), (9.8, 8.2)], [(12.5, 10.5), (12.6, 8.4)], [(14.9, 11.8), (15.3, 9.6)], [(7, 15), (5, 12.8)])),
        "blank" => (0, 0, []),
        _ => null,
    };

    /// <summary>The art `name` for a screen of this scale, or null where there is none of that name.</summary>
    internal static Art? Draw(string name, double scale)
    {
        if (Of(name) is not { } art) { return null; }
        var lines = art.Lines.Reverse().ToList();
        var n = (int)Math.Round(Side * scale);
        var pixels = new byte[n * n * 4];
        const int Fine = 4;
        for (var y = 0; y < n; y++)
        {
            for (var x = 0; x < n; x++)
            {
                var (seen, light) = (0, 0);
                for (var s = 0; s < Fine * Fine; s++)
                {
                    if (At(lines, (x + (s % Fine + 0.5) / Fine) / scale, (y + (s / Fine + 0.5) / Fine) / scale) is { } c) { seen++; light += c; }
                }
                if (seen == 0) { continue; }
                var i = (y * n + x) * 4;
                pixels[i] = pixels[i + 1] = pixels[i + 2] = (byte)(light / seen);
                pixels[i + 3] = (byte)(255 * seen / (Fine * Fine));
            }
        }
        return new Art((int)Math.Round(art.HotX * scale), (int)Math.Round(art.HotY * scale), pixels, n);
    }

    /// <summary>The colour at a point, of the topmost line or filling there; null beside them all.</summary>
    private static byte? At(List<Stroke> topFirst, double x, double y)
    {
        foreach (var s in topFirst)
        {
            var (inside, close) = (false, false);
            var ends = s.Fill is null ? s.Points.Length - 1 : s.Points.Length;
            for (var i = 0; i < ends; i++)
            {
                var (a, b) = (s.Points[i], s.Points[(i + 1) % s.Points.Length]);
                var (dx, dy) = (b.X - a.X, b.Y - a.Y);
                var long2 = dx * dx + dy * dy;
                var along = (x - a.X) * dx + (y - a.Y) * dy;
                var t = along <= 0 ? 0 : along >= long2 ? 1 : along / long2;
                var (ex, ey) = (x - a.X - t * dx, y - a.Y - t * dy);
                close |= ex * ex + ey * ey <= s.Width * s.Width / 4;
                if (a.Y > y != b.Y > y && x < a.X + (y - a.Y) / dy * dx) { inside = !inside; }
            }
            if (close) { return s.Ink; }
            if (inside && s.Fill is { } fill) { return fill; }
        }
        return null;
    }
}

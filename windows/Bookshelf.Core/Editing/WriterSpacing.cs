namespace Bookshelf.Core.Editing;

public readonly record struct WriterSpacing(double RowPitch, double LinePitch)
{
    private const double PointsPerPixel = 72.0 / 96.0;

    public static WriterSpacing For(double naturalRow, int wrapGap, int lineGap)
    {
        naturalRow = double.IsFinite(naturalRow) && naturalRow > 1 ? naturalRow : 1;
        wrapGap = Math.Max(0, wrapGap);
        lineGap = Math.Max(wrapGap, lineGap);
        return new WriterSpacing(naturalRow + wrapGap, naturalRow + lineGap);
    }

    public double RowPoints => RowPitch * PointsPerPixel;

    public double SpaceAfterPoints => (LinePitch - RowPitch) * PointsPerPixel;
}

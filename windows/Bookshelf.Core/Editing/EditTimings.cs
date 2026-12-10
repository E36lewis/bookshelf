using System.Globalization;

namespace Bookshelf.Core.Editing;

public sealed class EditTimings
{
    public const int SmallEditLines = 3;

    private const int Keep = 2000;
    private readonly List<double> _small = [];

    public int Count { get; private set; }

    public double Max { get; private set; }

    public int MaxAtLength { get; private set; }

    public (double Ms, int Lines) Bulk { get; private set; }

    public double Background { get; private set; }

    public void AddBackground(double ms, bool restart = false) => Background = (restart ? 0 : Background) + ms;

    public void Add(double ms, int lines, int length)
    {
        if (lines > SmallEditLines)
        {
            if (ms > Bulk.Ms) Bulk = (ms, lines);
            return;
        }
        Count++;
        if (_small.Count < Keep) _small.Add(ms);
        if (ms > Max)
        {
            Max = ms;
            MaxAtLength = length;
        }
    }

    public double Percentile(double fraction)
    {
        if (_small.Count == 0) return 0;
        var sorted = _small.Order().ToArray();
        var index = (int)Math.Ceiling(Math.Clamp(fraction, 0, 1) * sorted.Length) - 1;
        return sorted[Math.Clamp(index, 0, sorted.Length - 1)];
    }

    public string Summary => string.Create(
        CultureInfo.InvariantCulture,
        $"edits={Count} median={Percentile(0.5):F2} p90={Percentile(0.9):F2} max={Max:F2} maxAtLength={MaxAtLength} bulk={Bulk.Ms:F1} bulkLines={Bulk.Lines} background={Background:F0}");
}

using System.Text.Json;
using System.Text.Json.Serialization;

namespace Bookshelf.Core;

public sealed record AppState
{
    public const string FileName = "windows-app.json";

    private const long MaxBytes = 64 * 1024;

    private static readonly JsonSerializerOptions Json = new() { WriteIndented = true };

    [JsonPropertyName("lastProfileId")]
    public string? LastProfileId { get; init; }

    public static AppState Load(string folder)
    {
        try
        {
            var file = new FileInfo(Path.Combine(folder, FileName));
            if (!file.Exists || file.Length > MaxBytes) return new AppState();
            return JsonSerializer.Deserialize<AppState>(File.ReadAllText(file.FullName), Json) ?? new AppState();
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            return new AppState();
        }
    }

    public bool Save(string folder)
    {
        var path = Path.Combine(folder, FileName);
        var temp = path + ".tmp";
        try
        {
            File.WriteAllText(temp, JsonSerializer.Serialize(this, Json));
            File.Move(temp, path, overwrite: true);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            try
            {
                File.Delete(temp);
            }
            catch (Exception cleanup) when (cleanup is IOException or UnauthorizedAccessException)
            {
            }
            return false;
        }
    }
}

using Bookshelf.Ffi;

namespace Bookshelf.Core;

public static class ChannelNames
{
    public static string AppName(Channel channel) => channel switch
    {
        Channel.Stable => "Bookshelf",
        _ => "Bookshelf Preview",
    };

    public static string AppId(Channel channel) => channel switch
    {
        Channel.Stable => "io.github.e36lewis.Bookshelf",
        _ => "io.github.e36lewis.Bookshelf.Preview",
    };
}

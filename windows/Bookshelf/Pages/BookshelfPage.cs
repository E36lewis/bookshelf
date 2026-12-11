using Bookshelf.Services;
using Microsoft.UI.Xaml.Controls;

namespace Bookshelf.Pages;

public class BookshelfPage : Page
{
    internal static MainWindow Shell => MainWindow.Instance;

    internal static Session Session => MainWindow.Instance.Session;
}

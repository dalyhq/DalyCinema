using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Тайтлы сервера по готовому запросу: жанр, полка</summary>
static class ListScreen {
    public static UIElement Make(string name, string query) => Screen(name, () => Titles.View(query, Titles.Empty));
}

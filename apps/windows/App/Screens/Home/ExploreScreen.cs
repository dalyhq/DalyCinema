using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Полка витрины целиком или всё от одной студии</summary>
static class ExploreScreen {
    public static UIElement Make(string id, string name, Scope scope) {
        var all = new Catalog(CatalogSource.All, id, scope);
        return Screen(() => name.Length > 0 ? name : all.Title ?? "", () => all.View());
    }
}

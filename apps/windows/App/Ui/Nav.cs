using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace DalyCinema.Ui;

/// <summary>Место в стеке экранов. Экран не разбирают, пока он в стеке: вернулись назад — прокрутка, поля и фокус на месте</summary>
sealed class Place : Model {
    public Route? Route { get; init; }
    /// <summary>Этот экран сейчас перед человеком</summary>
    public bool Shown { get => Read(field); set => Write(ref field, value); }
    /// <summary>Есть куда возвращаться</summary>
    public bool Deep => Route != null;
    internal Owner Owner = null!;
    internal FrameworkElement View = null!;
    internal Control? Stood;
}

/// <summary>Раздел со своим стеком экранов; внизу — корень. Открыть маршрут: `Here&lt;Stack&gt;().Open(new Route.Friends())`</summary>
sealed class Stack : Model {
    public Grid View { get; } = new();
    private readonly List<Place> places = [];
    private readonly Func<UIElement> root;
    private readonly Owner? outer = Owner.Now;
    private readonly Space space = new();
    /// <summary>Сколько экранов поверх корня</summary>
    public int Depth { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Раздел сейчас открыт</summary>
    public bool Front { get => Read(field); set { Write(ref field, value); if (places.Count > 0) places[^1].Shown = value; } }

    public Stack(Func<UIElement> root) {
        this.root = root;
        View.SizeChanged += (_, e) => { space.Width = e.NewSize.Width; space.Height = e.NewSize.Height; };
    }
    /// <summary>Корень строится, когда раздел открыли впервые</summary>
    public void Begin() { if (places.Count == 0) Push(new Place()); }
    public void Open(Route r) {
        Begin();
        // Нажали дважды: второй такой же экран не нужен
        if (places[^1].Route is { } now && now.Equals(r)) return;
        Push(new Place { Route = r });
    }
    /// <summary>Есть что смотреть — обычная страница, нет — та же страница, пока сервер заводит тайтл</summary>
    public void Open(DiscoverItem d, bool releases = false) => Open(d.Available && d.TitleId is { } id ? new Route.Title(id, TitleCard.From(d)) : new Route.Missing(d, releases));

    private void Push(Place p) {
        if (places.Count > 0) {
            var was = places[^1];
            was.Stood = View.XamlRoot is { } x ? FocusManager.GetFocusedElement(x) as Control : null;
            was.Shown = false;
            was.View.Visibility = Visibility.Collapsed;
        }
        p.Owner = new Owner(outer);
        p.Owner.Give(this); p.Owner.Give(p); p.Owner.Give(space);
        p.Shown = Front;
        p.View = Box(p.Owner.Do(() => p.Route == null ? root() : Screens.Of(p.Route)));
        if (p.Route != null) p.View.FadeIn(200, 10);
        places.Add(p);
        View.Children.Add(p.View);
        Depth = places.Count - 1;
        Mark();
    }
    private void Mark() { if (places[^1].Route is { } r) Steps.Screen(r.Kind); }
    public bool Back() {
        if (!Leave()) return false;
        Mark();
        return true;
    }
    private bool Leave() {
        if (places.Count < 2) return false;
        var gone = places[^1];
        places.RemoveAt(places.Count - 1);
        View.Children.Remove(gone.View);
        gone.Shown = false;
        gone.Owner.Dispose();
        var now = places[^1];
        now.View.Visibility = Visibility.Visible;
        now.Shown = Front;
        now.Stood?.Focus(FocusState.Programmatic);
        Depth = places.Count - 1;
        return true;
    }
    public void Home() { while (Leave()) { } }
}

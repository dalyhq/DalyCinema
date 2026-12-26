using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Общее у подборок: карточка, форма и порядок</summary>
static class CollectionParts {
    /// <summary>Правит хозяин, а общую — ещё и администратор</summary>
    public static bool Edits(CollectionCard c) => c.Mine || c.Shared && App.Now.Model.Me?.Roles.Contains(Role.Admin) == true;
    public static string Meta(CollectionCard c) => Format.Titles(c.Count) + (c.Shared ? L(" · общая") : "");
    public const double Aspect = 8.0 / 3;

    /// <summary>Четыре первые афиши в ряд; пустые места видно, что пустые</summary>
    public static Press Tile(CollectionCard card) {
        var stack = Here<Stack>();
        var art = new Grid { ColumnSpacing = 2, CornerRadius = new(Metrics.Radius), Background = Ink.Ink1 };
        for (var i = 0; i < 4; i++) {
            art.ColumnDefinitions.Add(new());
            var cell = i < card.Posters.Count ? Picture(card.Posters[i], 90, false) : (FrameworkElement)Plate(null, Ink.Ink2);
            Grid.SetColumn(cell, i);
            art.Children.Add(cell);
        }
        var light = Plate(null, Ink.Of(Ink.White(0.06))).Also(b => { b.IsHitTestVisible = false; Grid.SetColumnSpan(b, 4); });
        art.Children.Add(light);
        art.SizeChanged += (_, e) => { var h = Math.Round(e.NewSize.Width / Aspect); if (double.IsNaN(art.Height) || Math.Abs(art.Height - h) > 0.5) art.Height = h; };
        var p = new Press(() => stack.Open(new Route.Collection(card.Id, card.Title)), Column(8, art, CardText(card.Title, Meta(card))).Top()) { Lit = Lit.None, Radius = Metrics.Radius, Label = $"{card.Title}, {Meta(card)}", VerticalAlignment = VerticalAlignment.Top };
        light.ShowIf(() => p.Over);
        return p;
    }

    /// <summary>Название и видимость: новая подборка или правка</summary>
    public static void Form(CollectionCard? card, Action<CollectionCard>? saved = null) {
        var app = App.Now.Model;
        var (title, shared, busy) = (new State<string>(card?.Title ?? ""), new State<bool>(card?.Shared == true), new State<bool>());
        // Показать всем решает только хозяин
        var mine = card?.Mine ?? true;
        Panel(card == null ? L("Новая подборка") : L("Изменить подборку"), s => {
            void Save() {
                if (string.IsNullOrWhiteSpace(title.Value) || busy.Value || app.Api is not { } api) return;
                busy.Value = true;
                app.Go(async () => {
                    try {
                        var body = mine ? Wire.Body(("title", title.Value.Trim()), ("shared", shared.Value)) : Wire.Body(("title", title.Value.Trim()));
                        var got = await (card != null ? api.Send<CollectionCard>("PATCH", $"/api/collections/{card.Id}", body) : api.Send<CollectionCard>("POST", "/api/collections", body));
                        if (card == null) app.Say(L("Подборка создана"));
                        s.Close();
                        app.Touch();
                        saved?.Invoke(got);
                    } catch (ApiError e) { app.Handle(e); } finally { busy.Value = false; }
                });
            }
            return Column(8, Field(title, L("Название"), done: Save, focus: true), mine ? Toggle(L("Показывать всем"), () => shared.Value, v => shared.Value = v, L("Менять подборку сможете только вы и\u00A0администратор.")) : null,
                PlayButton(card == null ? L("Создать") : L("Сохранить"), Save).Wide().Wait(() => busy.Value).When(() => !string.IsNullOrWhiteSpace(title.Value)).Margin(top: 8));
        }, 440);
    }

    /// <summary>Порядок сохраняется по «Готово»: закрыли иначе — остался прежний</summary>
    public static void Order(CollectionDetail c, Action<IReadOnlyList<TitleCard>> saved) {
        var app = App.Now.Model;
        var was = c.Items.DistinctBy(t => t.Id).ToList();
        var (items, busy) = (new State<IReadOnlyList<TitleCard>>(was), new State<bool>());
        Panel(L("Порядок"), s => {
            var rows = Reorder.Rows(() => items.Value, t => t.Id, t => t.Title, (t, handle) => Row(12, handle, Picture(t.Poster ?? t.Backdrop, 36, radius: 4).Size(36, 54), Txt(t.Title, 15, Weight.Medium, lines: 2).Grow()).Least(height: 64), (from, to) => items.Value = items.Value.Moved(from, to));
            var done = PlayButton(L("Готово"), () => {
                var next = items.Value;
                if (next.Select(t => t.Id).SequenceEqual(was.Select(t => t.Id))) { s.Close(); return; }
                busy.Value = true;
                app.Go(async () => {
                    if (await app.Act(null, a => a.Call("PATCH", $"/api/collections/{c.Card.Id}", Wire.Body(("order", next.Select(t => t.Id).ToArray()))))) { s.Close(); saved(next); }
                    busy.Value = false;
                });
            }).Wide().Wait(() => busy.Value).Margin(top: 14);
            var g = new Grid { RowDefinitions = { new() { Height = new(1, GridUnitType.Star) }, new() { Height = GridLength.Auto } } };
            Grid.SetRow(done, 1);
            g.Children.Add(Scroll(new Border { Child = rows, Padding = new(0, 0, 14, 0) })); g.Children.Add(done);
            return g;
        }, 480, scroll: false);
    }
}

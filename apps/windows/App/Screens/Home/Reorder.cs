using System.Numerics;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace DalyCinema.Ui;

/// <summary>
/// Строки, которые переставляют: за ручку мышью и пальцем, стрелками — когда ручка под фокусом. Пока строку тянут, список не меняется, двигаются только картинки строк:
/// иначе перестройка отобрала бы её у курсора. `move` — с какого места на какое; `row` получает ручку и ставит её где хочет.
/// </summary>
static class Reorder {
    public static Flex Rows<T>(Func<IReadOnlyList<T>> items, Func<T, string> key, Func<T, string> name, Func<T, Press, UIElement> row, Action<int, int> move) where T : notnull {
        Flex all = null!;
        var handles = new Dictionary<string, Press>();
        // Строка под курсором, её место, с какого захватили и куда встанет
        FrameworkElement? held = null; int from = 0, to = 0; double start = 0, last = 0; ScrollViewer? view = null;
        var tick = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(16) };

        int At(string k) => Quiet(items).Index().Where(x => key(x.Item) == k).Select(x => x.Index).FirstOrDefault(-1);
        static void Shift(UIElement e, double y, bool smooth) { e.TranslationTransition = smooth && !Calm ? new Vector3Transition { Duration = TimeSpan.FromMilliseconds(160) } : null; e.Translation = new Vector3(0, (float)y, 0); }
        void Update() {
            if (held == null) return;
            var dy = (view != null ? view.TransformToVisual(all).TransformPoint(new(0, last)).Y : last) - start;
            var tall = held.ActualHeight + all.Gap;
            double Top(int i) { double y = 0; for (var n = 0; n < i; n++) y += ((FrameworkElement)all.Children[n]).ActualHeight + all.Gap; return y; }
            var middle = Top(from) + held.ActualHeight / 2 + dy;
            to = from;
            for (var i = 0; i < all.Children.Count; i++) {
                var half = Top(i) + ((FrameworkElement)all.Children[i]).ActualHeight / 2;
                if (i > from && middle > half) to = i;
                if (i < from && middle < half) { to = i; break; }
            }
            for (var i = 0; i < all.Children.Count; i++) if (i != from) Shift(all.Children[i], i > from && i <= to ? -tall : i < from && i >= to ? tall : 0, true);
            Shift(held, dy, false);
        }
        // У края экрана список едет сам
        tick.Tick += (_, _) => {
            if (view == null) return;
            var way = last < 90 ? -1 : last > view.ViewportHeight - 60 ? 1 : 0;
            if (way == 0) return;
            view.ChangeView(null, view.VerticalOffset + way * 9, null, true);
            Update();
        };
        void Drop(bool keep) {
            if (held == null) return;
            tick.Stop();
            foreach (var e in all.Children) Shift(e, 0, false);
            held.Opacity = 1; Canvas.SetZIndex(held, 0); held = null;
            if (keep && to != from) move(from, to);
        }
        void Step(string k, int way) {
            var i = At(k);
            if (i < 0 || i + way < 0 || i + way >= Quiet(items).Count) return;
            move(i, i + way);
            // Строка переехала и по дороге потеряла фокус
            App.Later(() => { if (handles.TryGetValue(k, out var h)) h.Focus(FocusState.Keyboard); });
        }
        OnGone(tick.Stop);

        return all = Each(items, key, x => {
            var k = key(x);
            UIElement line = null!;
            var h = new Press(null, Sign(Ic.lines, 18, Ink.Text4).Center().Mid()) { Width = 36, Height = 44, Radius = 8, VerticalAlignment = VerticalAlignment.Center, HorizontalAlignment = HorizontalAlignment.Left, ManipulationMode = ManipulationModes.None }.Tip(L("Перетащите или нажимайте стрелки"));
            h.Bind(p => { var all = items(); p.Label = L("Переставить «%@»: %@ из\u00A0%@", name(x), all.Index().Where(i => key(i.Item) == k).Select(i => i.Index).FirstOrDefault() + 1, all.Count); });
            handles[k] = h;
            OnGone(() => { if (handles.GetValueOrDefault(k) == h) handles.Remove(k); if (held == line) Drop(false); });
            // Кнопка сама забирает курсор себе и считает событие своим
            h.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) => {
                if (held != null || e.Pointer.PointerDeviceType == PointerDeviceType.Mouse && !e.GetCurrentPoint(h).Properties.IsLeftButtonPressed) return;
                held = (FrameworkElement)line; from = to = all.Children.IndexOf(line);
                view = Above(all);
                last = e.GetCurrentPoint(view ?? (UIElement)all).Position.Y; start = e.GetCurrentPoint(all).Position.Y;
                held.Opacity = 0.8; Canvas.SetZIndex(held, 1);
                h.CapturePointer(e.Pointer);
                tick.Start();
            }), true);
            h.AddHandler(UIElement.PointerMovedEvent, new PointerEventHandler((_, e) => { if (held != line) return; last = e.GetCurrentPoint(view ?? (UIElement)all).Position.Y; Update(); }), true);
            h.AddHandler(UIElement.PointerReleasedEvent, new PointerEventHandler((_, _) => { if (held == line) Drop(true); }), true);
            h.AddHandler(UIElement.PointerCaptureLostEvent, new PointerEventHandler((_, _) => { if (held == line) Drop(true); }), true);
            h.PointerCanceled += (_, _) => { if (held == line) Drop(false); };
            h.AddHandler(UIElement.KeyDownEvent, new KeyEventHandler((_, e) => { if (e.Key is VirtualKey.Up or VirtualKey.Down) { e.Handled = true; Step(k, e.Key == VirtualKey.Up ? -1 : 1); } }), true);
            return line = row(x, h);
        });
    }
    /// <summary>Прокрутка, внутри которой стоит элемент</summary>
    public static ScrollViewer? Above(DependencyObject? e) { while (e != null && e is not ScrollViewer) e = VisualTreeHelper.GetParent(e); return e as ScrollViewer; }
    public static List<T> Moved<T>(this IReadOnlyList<T> all, int from, int to) { var next = all.ToList(); var x = next[from]; next.RemoveAt(from); next.Insert(to, x); return next; }
}

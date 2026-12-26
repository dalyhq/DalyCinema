using Microsoft.UI.Xaml;
using Windows.Storage;

namespace DalyCinema.Ui;

/// <summary>
/// Списки человека туда и обратно: файл других сервисов или прежнего сервера — сюда, своё — в файл.
/// Читает и переносит сервер, поэтому экран можно закрыть
/// </summary>
static class ListsScreen {
    public static UIElement Make() {
        var m = new ListsModel(App.Now.Model);
        Launch(m.Load);
        // Пока сервер занят, спрашиваем, как дела
        var place = Here<Place>();
        Launch(() => m.Job?.Going == true && place.Shown, async (on, ct) => { while (on) { await Task.Delay(1200, ct); await m.Reload(ct); } });
        return Screen(L("Импорт и\u00A0экспорт"), () => Live(() => !m.Loaded ? 0 : m.Job != null ? 1 : m.Counts == null ? 2 : 3, k => k switch {
            0 => LoadingView(), 1 => Course(m), 2 => FailView(m.Problem ?? "", () => m.Again()), _ => Choose(m),
        }), column: Metrics.Column).Drops(m.Send, L("Импорт"));
    }
    private static UIElement Trouble(ListsModel m) => Live(() => m.Problem is { } w ? Problem(w).Also(p => ((FrameworkElement)p).Margin(0, 10, 0, 10)) : null);

    private static UIElement Choose(ListsModel m) {
        var name = new State<string>("");
        void Find() { if (name.Value.Trim() is { Length: > 0 } who) m.Act(api => api.Call("POST", "/api/lists/import", Wire.Body(("name", who)))); }
        return Column(0, FormHead(L("Импорт")),
            FormRow(L("Выбрать файл"), m.Pick, sub: L("DalyCinema, Letterboxd, IMDb, MyAnimeList или\u00A0Shikimori"), arrow: false, trailing: Spin(16).Bind(r => { r.IsActive = m.Busy; r.Visibility = m.Busy ? Visibility.Visible : Visibility.Collapsed; })),
            App.Now.Model.Me?.Has(f => f.Catalogs) == false ? null : Row(12, Field(name, L("Имя на\u00A0AniList"), L("Или имя на\u00A0AniList"), plain: true, done: Find).Grow(), GhostButton(L("Найти"), Find, compact: true).When(() => !m.Busy && name.Value.Trim().Length > 0)).Margin(top: 14),
            Trouble(m),
            FormHead(L("Экспорт")),
            Each(() => Enum.GetValues<ListKind>().Select(k => (Kind: k, Count: m.Counts?[k] ?? 0)), x => x.Kind, x => x.Count == 0
                ? Rows.Fact(x.Kind.Title(), x.Kind.Note(), Txt(L("пусто"), 14, color: Ink.Text3)).Fade(0.5)
                : FormRow(x.Kind.Title(), () => m.Save(x.Kind), note: $"{x.Count}", sub: x.Kind.Note(), arrow: false, trailing: Sign(Ic.download, 18, Ink.Text3))));
    }

    /// <summary>Ход и итог. Состояние сменилось — строится заново, а числа внутри меняются на месте</summary>
    private static UIElement Course(ListsModel m) {
        var open = new State<bool>();
        ListImport J() => m.Job!;
        static UIElement Big(string s) => Txt(s, 20, Weight.Semi).Margin(0, 12, 0, 12);
        static UIElement? Note(string text, int n) => n > 0 ? Txt(text, 14, color: Ink.Text3).Margin(0, 6, 0, 6) : null;
        return Column(0, FormHead(J().From), Live(() => m.Job?.State, _ => {
            var j = J();
            return Column(0, [.. j.State switch {
                ImportState.Failed => (UIElement?[])[Problem((j.Error ?? L("Не\u00A0получилось")).Sentence())],
                ImportState.Ready => [Big(j.Same ? L("Всё это у\u00A0вас уже есть") : L("Нашли тайтлов: %@", j.Total)),
                    .. j.Same ? [] : j.Found.Select(p => FormFact(p.Name, $"{p.Count}")), j.Same ? null : Note(L("Уже есть у\u00A0вас: %@. Их импорт не\u00A0изменит.", j.Known), j.Known)],
                ImportState.Done => [Big(L("Перенесли тайтлов: %@", j.Result?.Moved ?? 0)), Note(L("Оставили как у\u00A0вас: %@", j.Result?.Kept ?? 0), j.Result?.Kept ?? 0), Note(L("Просмотров серий, которых здесь нет: %@", j.Result?.Lost ?? 0), j.Result?.Lost ?? 0)],
                _ => [Column(12, Txt(j.State == ImportState.Running ? L("Переносим") : L("Читаем список и\u00A0ищем тайтлы"), 20, Weight.Semi), Live(() => ProgressLine(m.Job?.Share ?? 0)),
                    Row(12, Txt(L("Экран можно закрыть, мы\u00A0продолжим."), 14, color: Ink.Text3).Grow(), Txt(() => m.Job is { Total: > 0 } now ? L("%@ из\u00A0%@", now.Done, now.Total) : "", 14, color: Ink.Text3, digits: true))).Margin(0, 12, 0, 12)],
            },
                j.State is ImportState.Ready or ImportState.Done && j.Missing.Count > 0 ? Column(0,
                    FormRow(L("Не\u00A0нашли: %@", j.Missing.Count), () => open.Value = !open.Value, arrow: false, trailing: Sign(Ic.down, 14, Ink.Text4).Bind(s => s.Icon = open.Value ? Ic.up : Ic.down)),
                    Live(() => open.Value, on => on ? Column(0, j.Missing.Select(x => Txt(x, 14, color: Ink.Text2).Margin(0, 8, 0, 8))) : null)) : null,
                Trouble(m),
                Row(20, j.State == ImportState.Ready && !j.Same && j.Total > 0 ? PlayButton(L("Перенести"), () => m.Act(api => api.Call("POST", "/api/lists/import/start"))).Wait(() => m.Busy) : null,
                    TextButton(j.Going ? L("Остановить") : L("Другой список"), () => m.Act(api => api.Call("DELETE", "/api/lists/import")), quiet: true).When(() => !m.Busy)).Margin(top: 20)]);
        }));
    }
}

sealed class ListsModel(AppModel app) : Model {
    /// <summary>Файл списка на сервере не больше</summary>
    private const long Most = 10 << 20;
    private readonly Owner owner = Owner.Now!;
    public ListExport? Counts { get => Read(field); private set => Write(ref field, value); }
    public ListImport? Job { get => Read(field); private set => Write(ref field, value); }
    public bool Loaded { get => Read(field); private set => Write(ref field, value); }
    public bool Busy { get => Read(field); private set => Write(ref field, value); }
    public string? Problem { get => Read(field); private set => Write(ref field, value); }

    public async Task Load(CancellationToken ct) {
        if (app.Api is not { } api) return;
        Problem = null;
        try { Counts = await api.Get<ListExport>("/api/lists/export", ct: ct); Job = await api.Find<ListImport>("/api/lists/import", ct: ct); } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (ApiError e) { Problem = e.Message; }
        if (!ct.IsCancellationRequested) Loaded = true;
    }
    public void Again() { Loaded = false; owner.Do(() => Launch(Load)); }
    /// <summary>Один неудачный вопрос хода не прерывает: спросим снова</summary>
    public async Task Reload(CancellationToken ct) {
        if (app.Api is not { } api) return;
        var was = Job?.State;
        try { var next = await api.Find<ListImport>("/api/lists/import", ct: ct); if (ct.IsCancellationRequested) return; Job = next; } catch (ApiError) { return; }
        if (Job?.State != ImportState.Done || was == ImportState.Done) return;
        app.Touch();
        try { Counts = await api.Get<ListExport>("/api/lists/export"); } catch (ApiError) { }
    }

    private void Run(Func<Api, Task> work) {
        if (Busy || app.Api is not { } api) return;
        (Busy, Problem) = (true, null);
        app.Go(async () => { try { await work(api); } catch (Exception e) when (e is (ApiError or DiskError) and not ApiError.Unauthorized) { Problem = e.Message; } finally { Busy = false; } });
    }
    public void Act(Func<Api, Task> work) => Run(async api => { await work(api); Job = await api.Find<ListImport>("/api/lists/import"); });

    public void Pick() => app.Go(async () => { if (await Files.Pick("*") is { } f) Send(f); });
    public void Send(StorageFile f) {
        // Прежний список ещё на экране: новый начинают, когда с ним закончили
        if (!Loaded || Job != null) return;
        Act(async api => {
            ulong size;
            try { size = (await f.GetBasicPropertiesAsync()).Size; } catch (Exception) { size = 0; }
            if (size > Most) throw Trouble(L("Файл списка — не\u00A0больше 10\u00A0МБ"));
            var data = await Files.Read(f, Most) ?? throw Trouble(L("Файл не\u00A0прочитался"));
            await api.Raw("POST", "/api/lists/import/file", [("name", f.Name)], file: data, timeout: Api.Patient);
        });
    }
    /// <summary>Сначала спросили, куда, потом скачали: не вышло — пустого файла не остаётся</summary>
    public void Save(ListKind k) => app.Go(async () => {
        if (Busy || await Files.Place($"{k.File()}-{DateTime.Now:yyyy-MM-dd}", k.Title(), k switch { ListKind.Json => ".json", ListKind.Mal => ".xml", _ => ".csv" }) is not { } to) return;
        Run(async api => {
            try { await FileIO.WriteBytesAsync(to, await api.Data($"/api/lists/export/{k.Raw()}")); app.Say(L("Сохранили")); } catch (Exception e) {
                try { await to.DeleteAsync(); } catch (Exception) { }
                if (e is ApiError) throw;
                App.Log(e);
                throw Trouble(L("Не удалось сохранить файл"));
            }
        });
    });
    private static DiskError Trouble(string words) => new(false, new IOException(words));
}

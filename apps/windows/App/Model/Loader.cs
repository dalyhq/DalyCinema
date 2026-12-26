namespace DalyCinema;

static class Errors {
    /// <summary>Слова ошибки для человека</summary>
    public static string Words(this Exception e) => e is ApiError or DiskError ? e.Message : L("Не удалось связаться с сервером");
}

/// <summary>
/// Загрузка одного ответа с состояниями «ждём / есть / ошибка». Обычно заводится в экране и сама перечитывает, когда меняется ключ:
/// <code>var home = Loader.Of(api => api.Get&lt;Home&gt;("/api/home"), () => app.Revision);</code>
/// Пока экран не перед человеком, ничего не спрашивает; вернулись — догоняет.
/// </summary>
sealed class Loader<T> : Model where T : class {
    private Func<Api, CancellationToken, Task<T>> work = null!;
    private readonly State<int> tries = new();
    public T? Value { get => Read(field); set => Write(ref field, value); }
    public string? Error { get => Read(field); private set => Write(ref field, value); }
    public bool Loading { get => Read(field); private set => Write(ref field, value); }
    public bool Settled => Value != null || Error != null;

    public void Again() => tries.Value++;
    public async Task Load(Func<Api, CancellationToken, Task<T>> how, CancellationToken ct = default) {
        var app = App.Now.Model;
        if (app.Api is not { } api) return;
        // Повтор после ошибки: видно, что снова ждём
        if (Value == null) Error = null;
        Loading = true;
        try {
            var v = await how(api, ct);
            if (ct.IsCancellationRequested) return;
            Value = v;
            Error = null;
        } catch (OperationCanceledException) { } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (Exception e) when (!ct.IsCancellationRequested) {
            // Старое содержимое полезнее экрана ошибки
            if (Value == null) Error = e.Words(); else app.Say(e.Words());
        } finally { if (!ct.IsCancellationRequested) Loading = false; }
    }
    /// <summary>`forget` — ключ означает другое содержимое: прежнее убирается сразу</summary>
    internal Loader<T> Begin<K>(Func<Api, CancellationToken, Task<T>> how, Func<K> key, bool forget) {
        work = how;
        var place = Maybe<Ui.Place>();
        var asked = false; (K, int) was = default;
        Launch(() => place?.Shown != false ? (key(), tries.Value) : ((K, int)?)null, async (k, ct) => {
            if (k is not { } now) return;
            // Вернулись на экран, а ничего не изменилось
            if (asked && was.Equals(now) && Settled) return;
            if (forget && asked) Value = null;
            (asked, was) = (true, now);
            await Load(work, ct);
        });
        return this;
    }
}
static class Loader {
    public static Loader<T> Of<T>(Func<Api, CancellationToken, Task<T>> how) where T : class => new Loader<T>().Begin(how, () => 0, false);
    /// <summary>Перечитать, когда сменится ключ; прежнее остаётся на экране, пока не придёт новое</summary>
    public static Loader<T> Of<T, K>(Func<Api, CancellationToken, Task<T>> how, Func<K> key, bool forget = false) where T : class => new Loader<T>().Begin(how, key, forget);
}

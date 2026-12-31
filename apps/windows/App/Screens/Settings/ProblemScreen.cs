using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Настройки → Аккаунт → «Сообщить о проблеме». Старый сервер и гость такого не умеют — строки нет</summary>
static class ProblemScreen {
    public static UIElement Make() {
        var app = App.Now.Model;
        var turn = new Turn();
        var text = new State<string>("");
        void Send() {
            var stack = Here<Stack>();
            turn.Go(async () => {
                if (app.Api is not { } api) return;
                await api.Call("POST", "/api/problems", Wire.Body(("text", text.Value.Trim()), ("app", Built.Version), ("system", $"Windows {Environment.OSVersion.Version}")));
                app.Say(L("Спасибо, сообщение отправлено"));
                stack.Back();
            });
        }
        return Screen(L("Сообщить о\u00A0проблеме"), () => Column(18,
            Field(text, L("Что случилось"), L("Что вы\u00A0делали и\u00A0что пошло не\u00A0так"), limit: 2000, lines: 6, focus: true),
            Txt(app.Me is { Problems: "developers", Settings.ShareProblems: not false }
                ? L("Сообщение увидят администратор и\u00A0разработчики. Версия добавится сама. Имена, адреса и\u00A0названия фильмов мы\u00A0вырезаем, но\u00A0лучше их\u00A0не\u00A0писать.")
                : L("Сообщение увидит администратор сервера."), 13, Weight.Normal, Ink.Text3),
            PlayButton(L("Отправить"), Send).Left().When(() => !turn.Busy && text.Value.Trim().Length > 0)), column: Metrics.Column);
    }
}

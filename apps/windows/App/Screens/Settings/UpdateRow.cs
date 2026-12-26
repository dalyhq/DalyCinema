using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;

namespace DalyCinema.Ui;

/// <summary>Первая строка «Настроек», когда вышла новая версия: что случилось, кнопка и ход — на одном месте. Нечего обновлять — строки нет</summary>
static class UpdateRow {
    private static Updates it => App.Now.Model.Updates;

    /// <summary>`width` — не шире списка разделов, когда раздел открыт рядом с ним</summary>
    public static UIElement Make(double width = double.PositiveInfinity) => Live(() => it.Version != null, on => on ? Rows.Narrow(Line(), width) : null);
    private static Flex Line() {
        var text = Txt(() => it.Now switch { Updates.Step.Loading => L("Скачиваем…"), Updates.Step.Installing => L("Устанавливаем…"), Updates.Step.Failed => L("Не\u00A0получилось обновить"), _ => L("Вышла версия\u00A0%@", it.Version ?? "") }, 15);
        AutomationProperties.SetLiveSetting(text, AutomationLiveSetting.Polite);
        var go = Live(() => it.Outside, page => GhostButton(L("Обновить"), it.Run, page ? Ic.external : null, compact: true)).ShowIf(() => it.Now is Updates.Step.Found or Updates.Step.Failed);
        return Column(0,
            Row(12, text.Grow(), go, Txt(() => $"{it.Share * 100:0}{Format.Nb}%", 14, color: Ink.Text3, digits: true).ShowIf(() => it.Now == Updates.Step.Loading), Spin(16).ShowIf(() => it.Now == Updates.Step.Installing)).Least(height: 50),
            Box(Hair(), Live(() => it.Now == Updates.Step.Loading ? it.Share : -1, p => p < 0 ? null : ProgressLine(p))).Size(height: 3)).Margin(bottom: 14);
    }
}

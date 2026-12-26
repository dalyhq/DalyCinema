using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;

namespace DalyCinema.Ui;

static class Bell {
    /// <summary>Колокольчик в шапке: точка — есть непрочитанное, сколько — в подсказке. Открывает уведомления</summary>
    public static UIElement Make() {
        var (inbox, stack) = (App.Now.Model.Inbox, Here<Stack>());
        var dot = Plate(null, Ink.Amber, 4).Size(8, 8).Right().Top().Margin(top: 8, right: 9).Also(d => d.IsHitTestVisible = false).ShowIf(() => inbox.Unread > 0);
        return Box(SignButton(Ic.bell, L("Уведомления"), () => stack.Open(new Route.Notices())).Bind(p => {
            var fresh = inbox.Unread > 0 ? L("%@ новых", inbox.Unread) : "";
            AutomationProperties.SetItemStatus(p, fresh);
            p.Tip(Format.Join(" · ", L("Уведомления"), fresh)!);
        }), dot).Left().Mid();
    }
}

using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

static class RecapInviteCard {
    /// <summary>
    /// Приглашение в «Итоги года» на главной; нажатие открывает RecapScreen. Главное действие экрана — на витрине, поэтому «Смотреть» здесь
    /// не отдельная кнопка, а подпись: нажимается вся карточка
    /// </summary>
    public static UIElement Make(RecapInvite invite) {
        var (app, space) = (App.Now.Model, Here<Space>());
        return Live(() => space.Compact, compact => {
            var words = Column(4, Txt(invite.Title, compact ? 30 : 40, Weight.Bold), Txt(invite.Text, 15, color: Ink.Text2));
            var watch = Plate(Row(8, Sign(Ic.play, 16), Txt(L("Смотреть"), 15, Weight.Semi, lines: 1)), Ink.Fill3, 10, Pads(18, 10)).Left().Bottom();
            var face = compact ? Column(16, words, watch) : Row(24, words.Bottom().Grow(), watch);
            return Box(
                new Press(() => RecapScreen.Open(new RecapAsk(invite.Year)), Plate(Box(Picture(invite.Art, Math.Min(space.Width, 1920), symbol: false), Scrim(), face.Bottom().Margin(20, 44, 20, 20)).Least(height: compact ? 188 : 200), Ink.Ink2, 12)) { Label = $"{invite.Title}. {invite.Text}", Lit = Lit.Ring, Radius = 12 },
                SignButton(Ic.close, L("Скрыть"), () => app.Go(() => app.SeenRecap(invite.Year)), 18, 40, Ink.Text2).Right().Top().Margin(top: 6, right: 6));
        }).Side();
    }
}

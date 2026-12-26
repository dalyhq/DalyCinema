using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace DalyCinema.Ui;

static partial class Kit {
    /// <summary>Крупное название — всегда целиком: у ранобэ бывает в сотню знаков, и оно важнее кегля</summary>
    public static TextBlock Heading(string text, double size) => Head(text, Math.Round(size * Format.HeadingScale(text)), Weight.Bold).Also(t => t.LineHeight = Math.Round(t.FontSize * 1.08));

    /// <summary>Название тайтла: картинкой, если она есть у провайдера, иначе — крупным текстом. В `width × height` картинка вписывается</summary>
    public static FrameworkElement TitleHeading(TitleCard card, double size, double width, double height) {
        var url = App.Now.Model.Api?.Image(card.Logo, Pictures.Step(width * Dots));
        if (url == null) return Heading(card.Title, size);
        var g = new Grid { MinHeight = height * 0.7 };
        Launch(async ct => {
            var b = await Pictures.Get(url, ct);
            if (ct.IsCancellationRequested) return;
            g.MinHeight = 0;
            // Эту картинку получить не вышло
            if (b == null || b.PixelWidth == 0) { g.Children.Add(Heading(card.Title, size)); return; }
            var k = Math.Min(width / b.PixelWidth, height / b.PixelHeight);
            g.Children.Add(new Image { Source = b, Width = b.PixelWidth * k, Height = b.PixelHeight * k, Stretch = Stretch.Uniform, HorizontalAlignment = HorizontalAlignment.Left }.FadeIn());
        });
        AutomationProperties.SetHeadingLevel(g, AutomationHeadingLevel.Level1);
        return g.Named(card.Title);
    }

    /// <summary>Описание в несколько строк; «Читать дальше» — только когда текст не поместился</summary>
    public static UIElement Overview(string text, double size = 15, int lines = 3) {
        var open = new State<bool>(); var cut = new State<bool>();
        var t = Txt(text, size, color: Ink.Text2, lines: lines, line: 1.5);
        t.IsTextTrimmedChanged += (_, _) => { if (t.IsTextTrimmed) cut.Value = true; };
        return Column(6, t.Bind(x => x.MaxLines = open.Value ? 0 : lines), Live(() => cut.Value ? TextButton(open.Value ? L("Свернуть") : L("Читать дальше"), () => open.Value = !open.Value) : null));
    }
}

using Microsoft.Graphics.Display;
using Windows.Media.Core;

namespace DalyCinema;

/// <summary>Что этот компьютер играет сам: от этого зависит, будет ли сервер перекодировать</summary>
static class Caps {
    // У Windows нет имени для AV1: подтип собирается из четырёх букв, как у остальных
    private const string av1 = "{31305641-0000-0010-8000-00AA00389B71}";
    private static readonly (string name, string[] kinds)[] videos = [
        ("h264", [CodecSubtypes.VideoFormatH264]), ("hevc", [CodecSubtypes.VideoFormatHevc]), ("av1", [av1]), ("vp9", [CodecSubtypes.VideoFormatVP90]),
    ];
    private static readonly (string name, string[] kinds)[] sounds = [
        ("aac", [CodecSubtypes.AudioFormatAac]), ("mp3", [CodecSubtypes.AudioFormatMP3]), ("flac", [CodecSubtypes.AudioFormatFlac]), ("opus", [CodecSubtypes.AudioFormatOpus]),
        ("alac", [CodecSubtypes.AudioFormatAlac]), ("ac3", [CodecSubtypes.AudioFormatDolbyAC3]), ("eac3", [CodecSubtypes.AudioFormatDolbyDDPlus]),
    ];

    /// <summary>
    /// Спрашиваем каждый раз: расширение HEVC или AV1 ставят из магазина, HDR включают в настройках экрана, окно уносят на другой монитор.
    /// Вместе с расширением HEVC приходят и 10 бит; о Dolby Vision молчим — Windows без лицензии его не умеет.
    /// </summary>
    public static async Task<ClientCaps> Now() {
        List<string> video = [], audio = [];
        var query = new CodecQuery();
        foreach (var (name, kinds) in videos) if (await Plays(query, CodecKind.Video, kinds)) video.Add(name);
        foreach (var (name, kinds) in sounds) if (await Plays(query, CodecKind.Audio, kinds)) audio.Add(name);
        // Не ответила система — играем то, что есть в любой Windows: остальное переделает сервер
        if (video.Count == 0) video.Add("h264");
        if (audio.Count == 0) audio.Add("aac");
        return new(AppModel.Platform, video.ToLossy(), audio.ToLossy(), new[] { "mp4", "webm" }.ToLossy(), Hdr && video.Exists(v => v != "h264"), 2160, 8);
    }
    private static async Task<bool> Plays(CodecQuery query, CodecKind kind, string[] kinds) {
        foreach (var k in kinds) try { if ((await query.FindAllAsync(kind, CodecCategory.Decoder, k)).Count > 0) return true; } catch (Exception e) { App.Log(e); }
        return false;
    }
    /// <summary>HDR включён на том экране, где сейчас окно</summary>
    private static bool Hdr {
        get {
            try {
                using var d = DisplayInformation.CreateForWindowId(App.Now.Window.AppWindow.Id);
                return d.GetAdvancedColorInfo().CurrentAdvancedColorKind == DisplayAdvancedColorKind.HighDynamicRange;
            } catch (Exception e) { App.Log(e); return false; }
        }
    }
}

namespace DalyCinema.Core;

/// <summary>Озвучка студии, которую человек любит или выбрал для самого тайтла. Here — уже на сервере; иначе только в раздачах</summary>
public sealed record DubMark(string Studio, bool Here = false) {
    public string Label => Here ? L("есть озвучка %@", Studio) : L("озвучка %@ есть в раздачах", Studio);
    /// <summary>Без раздач остаётся только то, что на сервере: на карточках — `card.Dub?.Shown(me.Features)`</summary>
    public DubMark? Shown(Features? features) => Here || features?.Downloads != false ? this : null;
}

/// <summary>До какой серии дошла студия</summary>
public sealed record DubReach(
    string StudioId,
    string Studio,
    DubReach.Place? Here = null,
    // Только если в раздачах озвучено дальше, чем на сервере
    DubReach.Place? Release = null,
    // Озвучено всё, что вышло
    bool All = false) {
    /// <summary>У фильма номеров нет</summary>
    public sealed record Place(int? Season = null, int? Episode = null) {
        public string Text => L("%@-й серии", Episode ?? 0) + (Season > 1 ? L(" %@-го сезона", Season) : "");
    }
    public string Id => StudioId;
    /// <summary>Без того, что нашлось только в раздачах</summary>
    public DubReach? OnServer => Here == null ? null : Release == null ? this : this with { Release = null, All = false };

    public string? Text => (Here ?? Release) is not { } p ? null
        : p.Episode == null ? (Here != null ? L("озвучка есть") : L("озвучка есть в\u00A0раздачах"))
        : Here != null && Release != null ? L("озвучено до %@, в\u00A0раздачах\u00A0— до %@", Here.Text, Release.Text)
        : All ? (Here != null ? L("озвучено всё, что вышло") : L("в\u00A0раздачах озвучено всё, что вышло"))
        : Here != null ? L("озвучено до %@", p.Text) : L("в\u00A0раздачах озвучено до %@", p.Text);
}

public sealed record Studio(string Id, string Name);
/// <summary>Любимые студии и та, в чьей озвучке человек и так смотрит</summary>
public sealed record MyDubs(Lossy<Studio> Studios = default, Studio? Suggest = null);

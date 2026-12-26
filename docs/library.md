# How the server reads your files

English · [Русский](library.ru.md) · [Українська](library.uk.md)

You don't have to rearrange anything: the server reads tidy folders and raw release names alike. There are three kinds of library:
movies, series and anime. The kind tells the server how to read the numbers in a name.

```
Movies/Red Lipstick (2023)/Red.Lipstick.2023.1080p.WEB-DL.mkv
Series/Northern Light (2025)/Season 1/Northern.Light.S01E02.720p.mkv
Anime/Saito-eki no Yoru/[Kawa-Subs] Saito-eki no Yoru - 02 [720p].mkv
Anime/Saito-eki no Yoru/Rus Sound/[Jaskier]/[Kawa-Subs] Saito-eki no Yoru - 02 [720p].mka
```

- **Dubs and subtitles in separate files** go next to the video or in subfolders. They are matched to an episode by name, and the
  studio is taken from the folder or file name. If the audio was made for a different edition, an administrator sets its offset in the player.
- **Several versions** of one movie (1080p and 4K) are combined into one title. The server picks the one your device can play
  without transcoding; if a person picks another, the choice is remembered.
- **Your own metadata**: `movie.nfo`, `tvshow.nfo`, `<episode>.nfo`, `poster.jpg`, `fanart.jpg`, `<episode>-thumb.jpg`. These take
  priority over data from the internet and are not overwritten by a refresh. Edits made on the website come before everything, `.nfo` included.
- **An `.nfo` can identify the file by itself**: a TMDB or IMDb number or a link to the movie's page is enough, and the video can then
  have any name.
- **Trailers and extras** are `Movie-trailer.mkv` (`-behindthescenes`, `-deleted`, `-featurette`, `-interview`, `-short`) next to
  the movie, or folders named `Trailers`, `Extras` or `Featurettes` inside the movie's folder.
- **Absolute numbering in anime**: if season one has 28 episodes, “Title - 30” becomes episode two of season two. A dub with the same
  number and the place where you stopped move along with it.
- **The year in the name** tells a reboot from the old series: “Quabrius (2023)” will not end up in “Quabrius” from 1999.
- **Subtitles**: SRT (Windows-1251 included), ASS with the fonts from the file, WebVTT. Image-based PGS and VobSub work only when
  they are embedded in the video; they are burned into the picture.

If the server doesn't recognize a file or isn't sure, the file waits in Manage → Library → Unmatched files and does not appear in the catalog.

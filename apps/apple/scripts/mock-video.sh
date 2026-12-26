#!/usr/bin/env bash
# Ролик для режима -mock: HLS с тремя озвучками, субтитры, спрайт превью. Не коммитится.
#   bash scripts/mock-video.sh <папка> && python3 -m http.server 4699 --bind 127.0.0.1 --directory <папка>
set -euo pipefail
out=${1:?папка}; mkdir -p "$out"; cd "$out"
i=0
for id in 1022 117 242 1064; do curl -fsSL -o "$i.jpg" "https://picsum.photos/id/$id/1920/1080"; i=$((i + 1)); done
ffmpeg -hide_banner -loglevel error -y $(for n in 0 1 2 3; do echo "-loop 1 -framerate 24 -t 45 -i $n.jpg"; done) \
  -filter_complex "$(for n in 0 1 2 3; do printf "[%d:v]scale=2400:-2,crop=1280:720:x='(iw-1280)*t/45':y='(ih-720)/2',setsar=1,format=yuv420p[v%d];" $n $n; done)[v0][v1][v2][v3]concat=n=4:v=1[v]" \
  -map '[v]' -c:v libx264 -preset veryfast -crf 24 -g 48 -keyint_min 48 -sc_threshold 0 -f hls -hls_time 6 -hls_playlist_type vod -hls_segment_type fmp4 -hls_fmp4_init_filename v.mp4 -hls_segment_filename 'v%03d.m4s' v.m3u8
for a in jaskier:220 anilibria:330 ja:440; do
  n=${a%%:*}
  ffmpeg -hide_banner -loglevel error -y -f lavfi -i "sine=f=${a##*:}:d=180,volume=0.15,aformat=channel_layouts=stereo" -c:a aac -b:a 96k -f hls -hls_time 6 -hls_playlist_type vod \
    -hls_segment_type fmp4 -hls_fmp4_init_filename "$n.mp4" -hls_segment_filename "$n%03d.m4s" "$n.m3u8"
done
# Скачанное: без звука, чтобы не зависеть от звуковой системы Mac
ffmpeg -hide_banner -loglevel error -y -i v.m3u8 -vf scale=640:-2 -c:v libx264 -preset veryfast -crf 30 -g 48 offline.mp4
ffmpeg -hide_banner -loglevel error -y -i v.m3u8 -vf "fps=1/5,scale=320:180,tile=5x4" -start_number 0 sb-%d.jpg
{
  echo '#EXTM3U'; echo '#EXT-X-VERSION:7'; echo '#EXT-X-INDEPENDENT-SEGMENTS'
  echo '#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",NAME="jaskier",LANGUAGE="ru",DEFAULT=YES,AUTOSELECT=YES,URI="jaskier.m3u8"'
  echo '#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",NAME="anilibria",LANGUAGE="ru",DEFAULT=NO,AUTOSELECT=NO,URI="anilibria.m3u8"'
  echo '#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",NAME="ja",LANGUAGE="ja",DEFAULT=NO,AUTOSELECT=NO,URI="ja.m3u8"'
  echo '#EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1280x720,CODECS="avc1.64001f,mp4a.40.2",AUDIO="a"'; echo 'v.m3u8'
} > master.m3u8
{
  echo WEBVTT; echo
  echo '00:00.000 --> 00:14.000'; echo 'Ранее в <i>«Станции Сайто»</i>'; echo
  echo '00:20.000 --> 01:02.000 line:5%'; echo '<i>Yoru no eki de, kimi wo matteru</i>'; echo
  echo '01:03.000 --> 02:19.000'; echo '— Поезд здесь не останавливается.'; echo '— Сегодня остановится.'; echo
} > subs.vtt

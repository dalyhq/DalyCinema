# syntax=docker/dockerfile:1.7
# Сервер, фоновые задачи и веб-интерфейс в одном образе. Собирается и на ARM64, и на x86-64.
# Торрент-движок работает внутри сервера; dalycinema-torrents — он же отдельной командой, если его выносят.
#   docker build -f infra/Dockerfile -t dalycinema .

FROM oven/bun:1.2.21 AS web
WORKDIR /src/apps/web
COPY apps/web/package.json apps/web/bun.lock ./
RUN bun install --frozen-lockfile --ignore-scripts
COPY apps/web ./
COPY locales /src/locales
# Версия сайта — из общего Cargo.toml
COPY Cargo.toml /src/
RUN bunx nuxt prepare && bun run build \
 && mkdir /maps && cp -r .output/public/_nuxt /maps/ \
 && find .output/public -name '*.map*' -delete \
 && find /maps -type f ! -name '*.js' ! -name '*.js.map' -delete

# Карты кода сайта: по ним Sentry показывает строку исходника. В образ не входят, забирает .github/workflows/images.yml
FROM scratch AS maps
COPY --from=web /maps /

FROM rust:1.100-slim-trixie AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# Крейты DalyHub: копия, см. vendor/dalyhub/README.md
COPY vendor ./vendor
# Сети улучшения картинки вшиваются в сервер
COPY apps/web/public/upscale ./apps/web/public/upscale
# Фразы сервера вшиваются при сборке
COPY locales ./locales
# Зависимости и сборка лежат в кеше docker: правка кода пересобирает только его
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p dalycinema-server -p dalycinema-torrents \
 && install -D -t /out target/release/dalycinema target/release/dalycinema-torrents

FROM debian:trixie-slim
LABEL org.opencontainers.image.title="DalyCinema" \
      org.opencontainers.image.description="Домашний кинотеатр на своём сервере" \
      org.opencontainers.image.licenses="PolyForm-Noncommercial-1.0.0"
# ffmpeg режет, перекодирует и достаёт субтитры; fpcalc снимает звуковые отпечатки для отметок
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl tini ffmpeg libchromaprint-tools \
 && rm -rf /var/lib/apt/lists/* \
 && install -d -m 1777 /data /media
COPY --from=server /out/ /usr/local/bin/
COPY --from=web /src/apps/web/.output/public /srv/web
COPY LICENSE.md THIRD-PARTY.md /usr/share/doc/dalycinema/
ENV DALYCINEMA_STATIC_DIR=/srv/web \
    DALYCINEMA_DATA_DIR=/data \
    DALYCINEMA_MEDIA_ROOTS=/media \
    DALYCINEMA_LISTEN=0.0.0.0:8500
USER 1000:1000
EXPOSE 8500
HEALTHCHECK --interval=15s --timeout=3s --start-period=20s --retries=5 \
  CMD curl -fsS http://127.0.0.1:8500/api/health >/dev/null || exit 1
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["dalycinema"]

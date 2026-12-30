# Wroom headless/VPS image — build and runtime stages on Arch Linux.
FROM archlinux:base-devel AS build
RUN pacman -Syu --noconfirm \
 && pacman -S --noconfirm --needed git nodejs npm rust webkit2gtk-4.1 gtk3 libsoup3 \
      librsvg openssl sqlite patchelf pkgconf clang
WORKDIR /src
COPY . .
RUN cd desktop && npm ci && npm run build \
 && cd src-tauri && cargo build --release --locked

FROM archlinux:base
RUN pacman -Syu --noconfirm \
 && pacman -S --noconfirm --needed webkit2gtk-4.1 gtk3 libsoup3 librsvg openssl sqlite \
      xorg-server-xvfb ttf-dejavu libappindicator-gtk3 alsa-lib ffmpeg python bubblewrap \
 && useradd -m -d /home/wroom wroom \
 && mkdir -p /data && chown -R wroom:wroom /data /home/wroom
COPY --from=build /src/desktop/src-tauri/target/release/wroom /usr/bin/wroom
COPY packaging/docker/entrypoint.sh /usr/local/bin/wroom-entrypoint
RUN chmod 755 /usr/local/bin/wroom-entrypoint
USER wroom
ENV HOME=/home/wroom \
    XDG_DATA_HOME=/data \
    WROOM_API_ENABLED=1 \
    WROOM_API_PORT=47821 \
    WROOM_API_ACCESS=lan
VOLUME ["/data"]
EXPOSE 47821
ENTRYPOINT ["/usr/local/bin/wroom-entrypoint"]

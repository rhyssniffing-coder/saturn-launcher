# saturn-server in a container (docs/server.md, section 3). Build context: the repository root:
#   docker build -f packaging/server/Dockerfile -t saturn-server .
#
# The image holds none of Minecraft's files. Prepare them on the host from your own Minecraft 26.3
# (saturn-prepare --prepare, see packaging/PLAY.txt) and mount the folder it writes, read-only:
#   docker run -d --name saturn -p 25565:25565 --stop-timeout 180 \
#     -v saturn-data:/data \
#     -v /path/to/.local/saturn-client/26.3:/opt/saturn/.local/saturn-client/26.3:ro \
#     -e SATURN_EULA=true -e SATURN_WHITELIST=true -e SATURN_PLAYERS=Alex,Steve -e SATURN_OP=Alex \
#     saturn-server
#
# SATURN_EULA=true accepts the Minecraft EULA (https://aka.ms/MinecraftEULA) for this server. The first
# start writes /data/server.toml from SATURN_* (EULA, WORLD, SEED, PORT, WHITELIST, PLAYERS, OP); later
# starts use the file. Manage it with `docker exec saturn saturn-server status|cmd|backup|logs ...`.
FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY . .
# The server build of the game (no sound, no controllers: it needs neither ALSA nor udev) as saturn-engine.
RUN cargo build --release --locked -p saturn-client --no-default-features --bin saturn-client \
    && cargo build --release --locked -p saturn-server --bin saturn-server \
    && mkdir /out && cp target/release/saturn-client /out/saturn-engine && cp target/release/saturn-server /out/

FROM debian:bookworm-slim
RUN useradd --system --home-dir /data --shell /usr/sbin/nologin saturn \
    && mkdir -p /data /opt/saturn/.local/saturn-client \
    && chown saturn:saturn /data
COPY --from=build /out/ /opt/saturn/
ENV PATH=/opt/saturn:$PATH \
    SATURN_NO_AUDIO=1
WORKDIR /data
VOLUME /data
EXPOSE 25565
USER saturn
# SIGTERM makes saturn-server stop the game cleanly (it saves first): give it --stop-timeout 180.
CMD ["sh", "-c", "test -f server.toml || saturn-server init --yes || exit 1; exec saturn-server run"]

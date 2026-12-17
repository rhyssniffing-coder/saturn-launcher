# The Play with friends relay, for anyone to run (docs/play-with-friends.md, "Running your own relay").
# Build context: the repository root (the workspace's manifests and lockfile):
#   docker build -f crates/saturn-relay/Dockerfile -t saturn-relay .
FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p saturn-relay \
    && cp target/release/saturn-relay /saturn-relay

FROM debian:bookworm-slim
COPY --from=build /saturn-relay /usr/local/bin/saturn-relay
ENV PORT=7000
EXPOSE 7000
USER nobody
CMD ["saturn-relay"]

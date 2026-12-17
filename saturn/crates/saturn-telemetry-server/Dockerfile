# Built from the repository root: docker build -f crates/saturn-telemetry-server/Dockerfile .
FROM rust:1-slim AS build
WORKDIR /src
# The root manifest only for the shared crate's workspace settings (edition, lints).
COPY Cargo.toml Cargo.toml
COPY crates/saturn-telemetry crates/saturn-telemetry
COPY crates/saturn-telemetry-server crates/saturn-telemetry-server
RUN cargo build --release --locked --manifest-path crates/saturn-telemetry-server/Cargo.toml

FROM debian:stable-slim
COPY --from=build /src/crates/saturn-telemetry-server/target/release/saturn-telemetry-server /usr/local/bin/
ENV SATURN_TELEMETRY_DB=/data/telemetry.sqlite3 SATURN_TELEMETRY_TRUST_PROXY=1
CMD ["saturn-telemetry-server"]

# syntax=docker/dockerfile:1
# Tests and vulnerability scans run in CI, so installing compiles only once.
FROM rust:1.100.0-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends libopus-dev libssl-dev libsqlite3-dev pkg-config cmake clang && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY native/ ./
RUN cargo build --locked --release && install -D -m 0755 target/release/wacopilot-native /out/wacopilot-native

FROM debian:trixie-slim
RUN apt-get update && apt-get upgrade -y --no-install-recommends && apt-get install -y --no-install-recommends ca-certificates gosu ffmpeg libopus0 libssl3t64 && rm -rf /var/lib/apt/lists/* && useradd -u 10001 -U -M copilot && install -d -o copilot -g copilot -m 0700 /data/v12
COPY --from=build /out/wacopilot-native /usr/local/bin/wacopilot-native
COPY --chmod=0755 native/entrypoint.sh /usr/local/bin/native-entrypoint
# The document and media sandboxes must hold with these exact libraries, as an unprivileged user.
RUN --network=none for check in document-sandbox-test document-qualification-test media-sandbox-test media-qualification-test; do gosu copilot wacopilot-native $check || exit 1; done
ENV V12_STATE_DIR=/data/v12 V12_ENABLE_WRITES=0 V12_PORT=8092
EXPOSE 8092
ENTRYPOINT ["/usr/local/bin/native-entrypoint"]

# syntax=docker/dockerfile:1
# Tests and vulnerability scans run in CI, so installing compiles only once.
FROM rust:1.100.0-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends libopus-dev libssl-dev libsqlite3-dev pkg-config cmake clang && rm -rf /var/lib/apt/lists/*
WORKDIR /src
# Dependencies first, in a layer of their own: an update compiles only GhostAnswer.
COPY native/Cargo.toml native/Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --locked --release && rm -rf src target/release/build/ghostanswer-native target/release/ghostanswer-native
COPY native/ ./
# Source timestamps can be older than the placeholder above: touch them so the app is always rebuilt.
RUN find src -type f -exec touch {} + && cargo build --locked --release && install -D -m 0755 target/release/ghostanswer-native /out/ghostanswer-native

FROM debian:trixie-slim
RUN apt-get update && apt-get upgrade -y --no-install-recommends && apt-get install -y --no-install-recommends ca-certificates gosu ffmpeg libopus0 libssl3t64 && rm -rf /var/lib/apt/lists/* && useradd -u 10001 -U -M copilot && install -d -o copilot -g copilot -m 0700 /data/v12
COPY --from=build /out/ghostanswer-native /usr/local/bin/ghostanswer-native
COPY --chmod=0755 native/entrypoint.sh /usr/local/bin/native-entrypoint
# The old name keeps the commands people already use.
RUN ln -s ghostanswer-native /usr/local/bin/wacopilot-native
# The document, plugin and media sandboxes must hold with these exact libraries, as an unprivileged user.
RUN --network=none for check in document-sandbox-test document-qualification-test plugin-qualification-test media-sandbox-test media-qualification-test; do gosu copilot ghostanswer-native $check || exit 1; done
ENV V12_STATE_DIR=/data/v12 V12_ENABLE_WRITES=0 V12_PORT=8092
EXPOSE 8092
ENTRYPOINT ["/usr/local/bin/native-entrypoint"]

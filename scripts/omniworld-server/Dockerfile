# Build context is the repository root:
#   docker compose -f scripts/omniworld-server/docker-compose.yml build
FROM rust:1-bookworm@sha256:ee8a3230f0354f37138a93947f3e75893448215e160623e125340aa2da114b1d AS builder
WORKDIR /build
# Only the server crate: the workspace root is the Tauri app, with heavy system deps.
COPY src-tauri/omniworld-server/ ./
# Detach the crate from the workspace so it builds standalone.
RUN printf '\n[workspace]\n' >> Cargo.toml
RUN cargo build --release

FROM debian:bookworm-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
RUN useradd --system --no-create-home --uid 10001 omniworld
COPY --from=builder /build/target/release/omniworld-server /usr/local/bin/omniworld-server
USER omniworld
EXPOSE 7878
ENTRYPOINT ["/usr/local/bin/omniworld-server"]

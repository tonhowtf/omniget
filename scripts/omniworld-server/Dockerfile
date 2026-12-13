# Build context is the repository root:
#   docker compose -f scripts/omniworld-server/docker-compose.yml build
FROM rust:1-bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 AS builder
WORKDIR /build
# Only the server crate: the workspace root is the Tauri app, with heavy system deps.
COPY src-tauri/omniworld-server/ ./
# Detach the crate from the workspace so it builds standalone.
RUN printf '\n[workspace]\n' >> Cargo.toml
RUN cargo build --release

FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
RUN useradd --system --no-create-home --uid 10001 omniworld
COPY --from=builder /build/target/release/omniworld-server /usr/local/bin/omniworld-server
USER omniworld
EXPOSE 7878
ENTRYPOINT ["/usr/local/bin/omniworld-server"]

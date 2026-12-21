# Build directly from a pinned repository commit before a binary release exists.
FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY src-tauri/Cargo.toml src-tauri/Cargo.toml
COPY src-tauri/src/main.rs src-tauri/src/main.rs
ENV CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_OPT_LEVEL=2
RUN cargo build --locked --release --jobs 3 -p elsewhere-server

FROM debian:bookworm-slim
RUN mkdir /data /sync && chown 10001:10001 /data /sync && chmod 700 /data /sync
COPY --from=build --chmod=0555 /app/target/release/elsewhere-server /usr/local/bin/elsewhere
USER 10001:10001
RUN elsewhere version
ENTRYPOINT ["elsewhere", "serve"]

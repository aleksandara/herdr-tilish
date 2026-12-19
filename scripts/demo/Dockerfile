# syntax=docker/dockerfile:1

FROM rust:1.89-slim AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM ghcr.io/charmbracelet/vhs:latest

RUN apt-get update && apt-get install -y --no-install-recommends \
    curl \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

ENV HERDR_INSTALL_DIR=/usr/local/bin
RUN curl -fsSL https://herdr.dev/install.sh | sh

COPY --from=builder /src/target/release/herdr-tilish /demo-plugin/herdr-tilish
COPY herdr-plugin.toml /tmp/herdr-plugin.toml
RUN awk ' \
      /^\[\[build\]\]$/ { skip = 1; next } \
      skip && /^$/ { skip = 0; next } \
      skip { next } \
      { gsub(/\.\/target\/release\/herdr-tilish/, "./herdr-tilish"); print } \
    ' /tmp/herdr-plugin.toml > /demo-plugin/herdr-plugin.toml \
    && rm /tmp/herdr-plugin.toml

COPY scripts/demo/setup-demo.sh /demo/setup-demo.sh
COPY scripts/demo/demo.tape /demo/demo.tape
RUN chmod +x /demo/setup-demo.sh

ENTRYPOINT ["/demo/setup-demo.sh"]

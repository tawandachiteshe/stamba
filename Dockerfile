# syntax=docker/dockerfile:1.7
# Stamba: one image for every service (web, workers, scheduler, migrate); the command differs.
# Build: docker build -t stamba .   See deploy/dokploy/README.md.

ARG RUST_VERSION=1.100
ARG NODE_VERSION=22
ARG DEBIAN=bookworm

# --- Frontend assets: public/build ---
FROM node:${NODE_VERSION}-${DEBIAN}-slim AS assets
WORKDIR /app
COPY package.json package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci --no-audit --no-fund
COPY vite.config.ts tsconfig.json components.json* ./
COPY resources ./resources
COPY public ./public
RUN npm run build

# --- Release binary, migrations built in ---
FROM rust:${RUST_VERSION}-${DEBIAN} AS binary
# Built on a server shared with other apps: two compile jobs keep memory to a couple of GB.
ARG CARGO_BUILD_JOBS=2
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY . .
# .cargo/config.toml puts intermediate files under $CARGO_HOME/build; both are cached between builds.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/build \
    cargo build --release --locked \
    && cp target/release/stamba /usr/local/bin/stamba

# --- Runtime ---
FROM debian:${DEBIAN}-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 tini \
    && rm -rf /var/lib/apt/lists/*
# uid 1000 by convention: the same user as Radicale, owning the DMS config folder and Radicale's
# data on the host (deploy/dokploy/README.md).
RUN groupadd --gid 1000 stamba && useradd --uid 1000 --gid 1000 --no-create-home --shell /usr/sbin/nologin stamba
WORKDIR /app
COPY --from=binary /usr/local/bin/stamba /app/stamba
COPY --from=assets /app/public ./public
COPY resources/views ./resources/views
RUN mkdir -p storage/app/exports storage/logs && chown -R stamba:stamba storage
USER stamba
ENV APP_ENV=production \
    APP_DEBUG=false \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000 \
    LOG_CHANNEL=stderr
EXPOSE 8000
ENTRYPOINT ["/usr/bin/tini", "--", "/app/stamba"]

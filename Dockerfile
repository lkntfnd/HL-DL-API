# syntax=docker/dockerfile:1
FROM node:24-bookworm-slim AS web
WORKDIR /web
RUN corepack enable
COPY terminal/package.json terminal/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY terminal/ ./
RUN pnpm build

FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p hldl-server -p hldl-monitor \
 && mkdir -p /out \
 && cp target/release/hldl-server target/release/hldl-monitor /out/

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /out/ /usr/local/bin/
COPY --from=web /web/dist/ /srv/terminal/
ENV HLDL_BIND=0.0.0.0:8080 \
    HLDL_LOG_FORMAT=json \
    HLDL_TERMINAL_DIR=/srv/terminal \
    RUST_LOG=info
EXPOSE 8080
USER nonroot:nonroot
ENTRYPOINT ["/usr/local/bin/hldl-server"]
CMD ["serve"]

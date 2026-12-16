# syntax=docker/dockerfile:1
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
ENV HLDL_BIND=0.0.0.0:8080 \
    HLDL_LOG_FORMAT=json \
    RUST_LOG=info
EXPOSE 8080
USER nonroot:nonroot
ENTRYPOINT ["/usr/local/bin/hldl-server"]
CMD ["serve"]

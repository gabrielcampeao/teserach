FROM rust:1.100.1-slim-trixie AS build
ARG BIN
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p tessera-${BIN} \
    && install -D target/release/tessera-${BIN} /out/app

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /out/app /app
USER 65532:65532
ENTRYPOINT ["/app"]

FROM rust:1.100.1-slim-trixie AS build
ARG BIN
ARG CARGO_BUILD_JOBS=6
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p teserach-${BIN} \
    && install -D target/release/teserach-${BIN} /out/app

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /out/app /app
USER 65532:65532
ENTRYPOINT ["/app"]

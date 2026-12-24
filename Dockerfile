# syntax=docker/dockerfile:1@sha256:572cebbc2b15e6f84c077742952674889cb63cd5e9b80abdffcbe587b6f19183
# Bootstrap from a pinned, multi-arch Alpine builder. The compiler actually
# used below is pinned separately, including on Rust release day.
FROM rust:1.100.0-alpine@sha256:8d0e82abfdf9a38071e07cabc5afba4ddbe077631a80e4e742a760c38beadc33 AS build
ARG TARGETARCH
WORKDIR /build
RUN apk add --no-cache ca-certificates build-base cmake curl linux-headers perl
COPY rust-toolchain.toml ./
RUN rustup show active-toolchain && rustc -V && rustup target list --installed | grep -q wasm32-unknown-unknown

# Pinned upstream wasm-bindgen releases, verified before extraction.
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) arch=x86_64; digest=9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f ;; \
      arm64) arch=aarch64; digest=99ffc93ce80081b91632e2b539b782821a8f3439ab0fddc645287462b2f55d3d ;; \
      *) echo "Unsupported image platform: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    package="wasm-bindgen-0.2.130-$arch-unknown-linux-musl"; \
    curl -fsSL --retry 3 "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/0.2.130/$package.tar.gz" -o /tmp/bindgen.tgz; \
    echo "$digest  /tmp/bindgen.tgz" | sha256sum -c -; \
    tar -xzf /tmp/bindgen.tgz -C /usr/local/bin --strip-components=1 "$package/wasm-bindgen"; \
    wasm-bindgen --version

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY scripts/build-web.sh ./scripts/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo fetch --locked --target "$(rustc -vV | sed -n 's/^host: //p')" --target wasm32-unknown-unknown

ARG CARGO_BUILD_JOBS=2
RUN --network=none --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=quackword-target-${TARGETARCH},target=/build/target,sharing=locked \
    CARGO_NET_OFFLINE=true scripts/build-web.sh && \
    cargo build --offline --locked --release --package wordle-play && \
    cp target/release/wordle-play /wordle-play && \
    mkdir -p /state/data /state/puzzles && \
    chmod 0700 /state/data /state/puzzles && \
    touch /state/data/.keep /state/puzzles/.keep
COPY web ./web
RUN --network=none /wordle-play --version

FROM scratch AS runtime
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=build --chmod=0555 /wordle-play /wordle-play
COPY --from=build /build/web /web
COPY LICENSE /licenses/wordle-tui
COPY crates/wordle-lexicon/data/LICENSE /licenses/wordle-list
COPY --from=build --chown=10001:10001 /state/ /
ENV WORDLE_DATA_DIR=/data \
    WORDLE_PUZZLE_DIR=/puzzles \
    WORDLE_WEB_DIR=/web \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
USER 10001:10001
WORKDIR /data
HEALTHCHECK --interval=30s --timeout=5s --retries=3 CMD ["/wordle-play", "check-data"]
ENTRYPOINT ["/wordle-play"]
CMD ["play"]

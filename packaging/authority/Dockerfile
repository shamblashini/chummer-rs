# The chummer-rs authority server: hosts online campaigns.
# Build from the repository root:
#   docker build -f packaging/authority/Dockerfile -t chummer-authority .
# Multi-arch (what the release workflow publishes to ghcr.io):
#   docker buildx build --platform linux/amd64,linux/arm64 -f packaging/authority/Dockerfile .
# The compile stage runs on the build machine's own architecture and
# cross-compiles for the target one.
FROM --platform=$BUILDPLATFORM public.ecr.aws/docker/library/rust:1-bookworm AS build
ARG TARGETARCH
# The release channel the server reports (stable or delta).
ARG CHUMMER_CHANNEL=stable
WORKDIR /src
RUN case "${TARGETARCH:-amd64}" in \
      amd64) echo x86_64-unknown-linux-gnu > /rust-target ;; \
      arm64) echo aarch64-unknown-linux-gnu > /rust-target ;; \
      *) echo "unsupported architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac \
 && if [ "$(cat /rust-target)" = aarch64-unknown-linux-gnu ] && [ "$(uname -m)" != aarch64 ]; then \
      apt-get update \
      && apt-get install -y --no-install-recommends gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
      && rm -rf /var/lib/apt/lists/*; \
    fi \
 && rustup target add "$(cat /rust-target)"
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc \
    AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar
COPY . .
RUN t="$(cat /rust-target)" \
 && CHUMMER_CHANNEL="$CHUMMER_CHANNEL" cargo build --release --locked -p chummer-authority --target "$t" \
 && cp "target/$t/release/chummer-authority" /usr/local/bin/chummer-authority

FROM public.ecr.aws/docker/library/debian:bookworm-slim
LABEL org.opencontainers.image.source="https://github.com/shamblashini/chummer-rs" \
      org.opencontainers.image.description="chummer-authority: the authority server for chummer-rs online campaigns" \
      org.opencontainers.image.licenses="GPL-3.0-or-later"
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --home /data --create-home chummer
COPY --from=build /usr/local/bin/chummer-authority /usr/local/bin/chummer-authority
# The game data the server applies changes with.
COPY resources/data /usr/share/chummer-rs/resources/data
COPY resources/lang /usr/share/chummer-rs/resources/lang
COPY resources/customdata /usr/share/chummer-rs/resources/customdata
ENV CHUMMER_RESOURCES=/usr/share/chummer-rs/resources \
    CHUMMER_DATA=/data \
    CHUMMER_LISTEN=0.0.0.0:7470 \
    RUST_LOG=info
USER chummer
VOLUME /data
EXPOSE 7470/tcp
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s CMD curl -fsS http://127.0.0.1:7470/health || exit 1
ENTRYPOINT ["/usr/local/bin/chummer-authority"]
CMD ["serve"]

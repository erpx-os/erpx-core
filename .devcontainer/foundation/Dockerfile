FROM node:26.11.1-trixie@sha256:32fa97f3363975684b08bf4e8a68a47c7905175cc20275b50b974bbd02aba731 AS node
FROM oven/bun:1.4.3-debian@sha256:923bedb355f7746666659f71e724998159a5c8c54bd1cb1030e1975a0698415b AS bun
FROM rust:1.99.1-trixie@sha256:09027f873d45b8ecd1dc86f1fa13b7a62b875c961f017a0e331267b350430137
RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential ca-certificates git libssl-dev pkg-config sccache \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add --toolchain 1.99.1 rustfmt clippy \
    && rustc --version | grep -q '^rustc 1\.99\.1 ' \
    && test -x "$(command -v sccache)" \
    && test -x "$(command -v cargo)" \
    && test -x "$(command -v rustfmt)" \
    && test -x "$(command -v cargo-clippy)"
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=bun /usr/local/bin/bun /usr/local/bin/bun
RUN apt-get update \
    && apt-get install -y --no-install-recommends python3 python3-pip python3-venv \
    && rm -rf /var/lib/apt/lists/* \
    && ln -s /usr/local/bin/bun /usr/local/bin/bunx \
    && test "$(node --version)" = v26.11.1 \
    && test "$(bun --version)" = 1.4.3 \
    && python3 --version \
    && python3 -m pip --version \
    && python3 -m venv /tmp/erpx-venv-probe \
    && rm -rf /tmp/erpx-venv-probe
RUN rustup target add --toolchain 1.99.1 wasm32-unknown-unknown \
    && rustup target list --installed --toolchain 1.99.1 | grep -qx 'wasm32-unknown-unknown'
RUN set -eu; \
    case "$(dpkg --print-architecture)" in \
      arm64) asset=dx-aarch64-unknown-linux-gnu.tar.gz; sum=f471ae1f16f73e4c9cf54063b50b1ced65f9a424dd1bb36436ab6a46cf1cb1a2 ;; \
      amd64) asset=dx-x86_64-unknown-linux-gnu.tar.gz; sum=e65f1985faa9b707bed40daab41ec4f12a842901350b033eaf0c27b8d8aa0566 ;; \
      *) echo "unsupported architecture: $(dpkg --print-architecture)" >&2; exit 1 ;; \
    esac; \
    curl -fsSL "https://github.com/DioxusLabs/dioxus/releases/download/v0.8.0-alpha.4/$asset" -o /tmp/dx.tar.gz; \
    printf '%s  %s\n' "$sum" /tmp/dx.tar.gz | sha256sum -c -; \
    tar -xzf /tmp/dx.tar.gz -C /usr/local/bin dx; \
    rm -f /tmp/dx.tar.gz; \
    dx --version | grep -qFx 'dioxus 0.8.0-alpha.4 (d1d8839)'
ENV SCCACHE_DIR=/sccache CARGO_INCREMENTAL=0
WORKDIR /workspace/erpx

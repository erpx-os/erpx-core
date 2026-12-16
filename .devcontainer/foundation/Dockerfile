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
ENV SCCACHE_DIR=/sccache CARGO_INCREMENTAL=0
WORKDIR /workspace/erpx

FROM rust:1.100.1-trixie@sha256:d8efef4176c256ac3b3a94cb964ce570e37906df5a818b4e8a0993a886b5932f
RUN apt-get update && apt-get install -y --no-install-recommends jq python3 openssh-client git && rm -rf /var/lib/apt/lists/*
WORKDIR /opt/source
COPY Cargo.toml Cargo.lock ./
COPY crates/relay/Cargo.toml crates/relay/
RUN mkdir -p src crates/relay/src && touch src/main.rs crates/relay/src/main.rs && cargo vendor --locked /opt/vendor >/opt/vendor.toml
COPY --chmod=755 worker/arm /usr/local/bin/donagent-job
USER 65534:65534

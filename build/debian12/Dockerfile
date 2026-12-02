# The Debian 12 package build (the development repository's Package workflow and the
# public repository's Build workflow): the oldest qualified glibc/WebKitGTK baseline
# with its build tools, Rust and Node installed once. build/debian12/run.sh
# builds it where the machine does not have it yet, and Docker keeps it there, so a build
# no longer installs them every time. A change to this file, rust-toolchain.toml or .nvmrc
# gives a new image. The base is pinned by digest, so a replaced image on Docker Hub does not
# get in; Dependabot moves the digest.
FROM debian:12@sha256:d74df7598108a173a621eda4d58a2adbf850b2d9a9d81bc2cca1a6c21174a880

RUN apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=20 update \
 && apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=20 install -y --no-install-recommends \
      build-essential ca-certificates curl file git pkg-config xz-utils zstd \
      libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libdbus-1-dev \
      libayatana-appindicator3-dev librsvg2-dev libasound2-dev \
 && rm -rf /var/lib/apt/lists/*

# The toolchain of rust-toolchain.toml. The build runs as the runner's user, so rustup's
# folders are writable by anyone.
ARG RUST_TOOLCHAIN
ENV RUSTUP_HOME=/opt/rustup PATH=/opt/cargo/bin:$PATH RUSTUP_MAX_RETRIES=10
# Three tries: from our runners' network, downloads from static.rust-lang.org are often cut off
# while several machines fetch at once.
RUN for try in 1 2 3; do \
      curl --retry 5 --retry-all-errors --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | CARGO_HOME=/opt/cargo sh -s -- -y --profile minimal --no-modify-path \
            --default-toolchain "$RUST_TOOLCHAIN" --component rustfmt,clippy \
        && break; \
      [ "$try" = 3 ] && exit 1; sleep 30; \
    done \
 && /opt/cargo/bin/rustc --version \
 && chmod -R a+rwX /opt/rustup /opt/cargo

# The Node of .nvmrc, checked against nodejs.org's list of checksums.
ARG NODE_VERSION
RUN cd /tmp \
 && case "$(dpkg --print-architecture)" in \
      amd64) node_arch=x64 ;; \
      arm64) node_arch=arm64 ;; \
      *) echo "unsupported architecture: $(dpkg --print-architecture)" >&2; exit 1 ;; \
    esac \
 && curl -sSfO --retry 5 --retry-all-errors "https://nodejs.org/dist/v$NODE_VERSION/node-v$NODE_VERSION-linux-$node_arch.tar.xz" \
 && curl -sSf --retry 5 --retry-all-errors "https://nodejs.org/dist/v$NODE_VERSION/SHASUMS256.txt" \
      | grep " node-v$NODE_VERSION-linux-$node_arch.tar.xz\$" | sha256sum -c - \
 && tar -xJf "node-v$NODE_VERSION-linux-$node_arch.tar.xz" -C /usr/local --strip-components=1 \
      --exclude CHANGELOG.md --exclude LICENSE --exclude README.md \
 && rm "node-v$NODE_VERSION-linux-$node_arch.tar.xz" \
 && node --version

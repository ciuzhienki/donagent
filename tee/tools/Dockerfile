FROM node:22-bookworm-slim@sha256:c88745c2d38bc82ba20d2bdfdb18423b1d2b8968dbcfc6dbae140044ed14b31e AS phala
WORKDIR /opt/phala
COPY tools/package*.json ./
RUN npm ci --ignore-scripts --no-fund --no-audit

FROM gcr.io/google.com/cloudsdktool/google-cloud-cli:stable@sha256:b4da8a04eb8ea922f0451c971b906e3a893b26a9517e4a00b6a146c7cad41cd1
COPY tools/requirements.lock /opt/requirements.lock
RUN apt-get update && apt-get install --no-install-recommends -y mtools dosfstools python3-venv libstdc++6 \
    && python3 -m venv /opt/venv && /opt/venv/bin/pip install --no-cache-dir --only-binary=:all: --require-hashes -r /opt/requirements.lock
COPY --from=phala /usr/local/bin/node /usr/local/bin/node
COPY --from=phala /opt/phala /opt/phala
ENV PATH="/opt/phala/node_modules/.bin:${PATH}"
ADD --chmod=0644 --checksum=sha256:2b02b03dd881ecba5b4b5987b12786013d51a44478590a80f252169b5d949161 https://raw.githubusercontent.com/Dstack-TEE/dstack/v0.6.9/dstack/scripts/bin/dstack-cloud /opt/dstack_cloud.py
COPY machine.py protocol.py compose.yaml /opt/
ENV HOME=/tmp
USER 65532:65532
ENTRYPOINT ["/opt/venv/bin/python", "-B", "/opt/machine.py"]

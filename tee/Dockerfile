FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS task
RUN apt-get update && apt-get install --no-install-recommends -y python3 && rm -rf /var/lib/apt/lists/*

FROM task
RUN apt-get update && apt-get install --no-install-recommends -y libseccomp2 && rm -rf /var/lib/apt/lists/*
COPY --from=task /usr /jail/usr
RUN cd /jail && ln -s usr/bin bin && ln -s usr/lib lib && ln -s usr/lib64 lib64 && mkdir work tmp dev && chmod 1777 tmp && mkdir etc && cp -a /etc/alternatives etc/
COPY worker.py protocol.py /opt/
USER 65532:65532
ENTRYPOINT ["/usr/bin/python3", "-B", "/opt/worker.py"]

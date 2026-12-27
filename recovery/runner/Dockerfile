FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends python3 restic openssh-client ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home recovery \
    && mkdir -p /repository /run/secrets /run/vision-recovery /app \
    && chown 10001:10001 /repository /run/secrets /run/vision-recovery \
    && chmod 0700 /repository /run/secrets /run/vision-recovery
COPY recovery/runner/runner.py recovery/runner/socket_server.py recovery/runner/test_runner.py recovery/runner/test_vision.py /app/
COPY recovery/runner/sftp_config.py recovery/runner/sftp_connect.py recovery/runner/test_sftp_config.py /app/
COPY recovery/runner/s3_config.py recovery/runner/test_s3_config.py /app/
COPY recovery/runner/retention.py recovery/runner/test_retention.py /app/
USER 10001:10001
ENTRYPOINT ["/usr/bin/python3", "/app/runner.py"]

# Radicale as Stamba runs it in production (deploy/dokploy/compose.yml); the lab builds the same.
FROM python:3.12-slim
RUN pip install --no-cache-dir "radicale==3.5.*"
COPY stamba_rights.py start.sh /stamba/
ENV PYTHONPATH=/stamba
# The dashboard writes into the same folder, as uid 1000; see README.md.
USER 1000:1000
EXPOSE 5232
ENTRYPOINT ["/bin/sh", "/stamba/start.sh"]

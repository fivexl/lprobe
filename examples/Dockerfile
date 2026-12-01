FROM nginx:alpine
COPY --from=ghcr.io/fivexl/lprobe:latest /lprobe /bin/lprobe
# Example healthcheck — same flags the tool is built for:
HEALTHCHECK --interval=15s --timeout=5s --start-period=5s --retries=3 \
  CMD ["lprobe", "-mode=http", "-port=80", "-endpoint=/"]

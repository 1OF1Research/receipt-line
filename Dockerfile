FROM scratch
COPY target/release/receipt-line /receipt-line
ENV PORT=8080
EXPOSE 8080
CMD ["/receipt-line", "serve"]

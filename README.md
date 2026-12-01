# Receipt Line

A four-agent checking line, built fresh for the Zyrelyx Global AI
Hackathon (build window Dec 1–7, 2026).

One real piece of work goes in — a claim plus its sources — and four
narrow agents pass it along:

1. **Gather** builds a structured packet and rejects malformed input
   with a named reason. A dead source is marked unavailable in the
   trace; anything it would have supported stands unverified, never
   guessed.
2. **Check** tests each statement against the packet's sources. Every
   supported verdict carries the exact source passage it rests on.
3. **Challenge** tries to prove the checked result wrong: figures that
   appear in no source, and statements a source negates. Anything it
   breaks goes back to Check once, then stands marked Challenged if it
   still breaks.
4. **Summarize** writes the plain summary, with the ordered receipt
   ledger attached — every handoff, verdict, and retry, in order, so a
   judge can re-run and re-check the whole run.

## Live deployment

https://receipt-line-zyrelyx.fly.dev/ — paste a claim and its
sources (one per line as `name | text`), run the line, and read
the verdicts with the full receipt ledger. The deployment serves
the same binary as the source below (statically linked, `serve`
mode, port read from `PORT`).

## Run it

```
cargo test          # five tests: clean support, wrong figure challenged,
                    # dead source unverified, empty claim rejected, trace order
cargo run           # demo: one clean run, one broken claim caught live
cargo run -- serve 8787   # web page at http://127.0.0.1:8787
```

Std-only Rust: no dependencies, nothing to install beyond a Rust
toolchain. The release binary is statically linked
(`RUSTFLAGS="-C target-feature=+crt-static" cargo build --release`),
so the Docker image is `FROM scratch` with the one binary inside;
`fly.toml` in this directory carries the deployment shape.

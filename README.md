# Ironwood Sentinel

Readiness and conformance checks for Zcash infrastructure in the Ironwood (NU6.3) era.

`ironwood-check` runs read-only probes against lightwalletd / Zaino endpoints and reports whether they are actually ready for the post-Ironwood network — not just whether they look healthy.

```
$ ironwood-check endpoint zec.rocks:443

Ironwood readiness: 100%  (zec.rocks:443)

PASS  TCP reachability             connected to 137.66.62.60:443
PASS  TLS handshake (ALPN h2)      TLS OK, ALPN negotiated h2
...
```

## What it will test

- Endpoint reachability, TLS, and HTTP/2 (gRPC) support
- `GetLightdInfo`: server version, chain, and NU6.3 consensus branch
- Chain tip lag against the public network
- Ironwood fields in compact blocks and subtree roots
- v6 transaction decode round-trips
- Server versions against the known-good list
- (Planned) wallet behavioral suite on regtest: receive, spend, reorg, restore, migration recovery
- (Planned) ZIP 318 migration-plan linter: canonical denominations, residual caps, anchor-height buckets

## What it never does

No seed phrases. No keys. No fund movement. Endpoint checks are read-only and low-volume. This is defensive testing tooling.

## Status

Early. TCP and TLS checks work today; the gRPC checks land next. JSON output (`--json`) and CI-friendly exit codes are in.

## License

MIT OR Apache-2.0

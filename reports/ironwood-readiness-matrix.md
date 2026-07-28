# Ironwood Readiness Matrix — public lightwalletd endpoints

Measurements taken with [`ironwood-check`](https://github.com/DanielDerefaka/ironwood-sentinel) on July 28, 2026, the day NU6.3 "Ironwood" activated on Zcash mainnet at block 3,428,143.

Every check here is read-only and low-volume: a TLS handshake, `GetLightdInfo`, `GetLatestTreeState`, and one `GetBlock` at the tip. No keys, no transactions, no load.

## Before activation (~90 blocks / 2 hours ahead, height 3,428,051)

All five live zec.rocks endpoints, scanned within a 20-second window:

| Endpoint | Reach | TLS (h2) | Server | Synced | Version floor | Ironwood tree | Compact metadata |
|---|---|---|---|---|---|---|---|
| zec.rocks | PASS | PASS | ECC LightWalletD v0.5.1 | PASS | PASS (≥0.5) | pre-activation | pre-activation |
| na.zec.rocks | PASS | PASS | ECC LightWalletD v0.5.1 | PASS | PASS | pre-activation | pre-activation |
| eu.zec.rocks | PASS | PASS | ECC LightWalletD v0.5.1 | WARN¹ | PASS | pre-activation | pre-activation |
| ap.zec.rocks | PASS | PASS | ECC LightWalletD v0.5.1 | WARN¹ | PASS | pre-activation | pre-activation |
| sa.zec.rocks | PASS | PASS | ECC LightWalletD v0.5.1 | WARN¹ | PASS | pre-activation | pre-activation |

¹ A block or two behind the estimated tip at scan time — normal propagation lag, not a fault.

Notes:

- Every endpoint self-reported the pending upgrade correctly: `next upgrade: NU6.3 @ 3428143`, consensus branch `5437f330`. The tool reads that value from the server rather than hardcoding the activation height.
- The Ironwood checks report "pre-activation" rather than failing: before block 3,428,143 an empty Ironwood commitment tree is correct behavior, not a defect. Distinguishing those two cases is most of the reason this tool exists.
- One legacy default is gone: `mainnet.lightwalletd.com:9067` — the historical default endpoint still referenced in older wallet configs and docs — no longer resolves in DNS at all. Anything still pointed at it fails before Ironwood is even a factor.

## After activation (height 3,428,145 — two blocks past the boundary)

All five endpoints rescanned automatically as the chain crossed the activation height, within a 42-second window (14:09:54–14:10:36 UTC):

| Endpoint | Branch = NU6.3 | Synced | Ironwood tree | Compact metadata |
|---|---|---|---|---|
| zec.rocks | PASS (37a5165b) | PASS | PASS | PASS — tree size 4 |
| na.zec.rocks | PASS (37a5165b) | PASS | PASS | PASS — tree size 4 |
| eu.zec.rocks | PASS (37a5165b) | PASS | PASS | PASS — tree size 4 |
| ap.zec.rocks | PASS (37a5165b) | PASS | PASS | PASS — tree size 4 |
| sa.zec.rocks | PASS (37a5165b) | WARN¹ | PASS | PASS — tree size 4 |

¹ One block behind its own estimated tip at scan time; caught up on the next poll.

What the crossing looked like from the outside:

- The consensus branch flipped `5437f330 → 37a5165b` on every endpoint. The expected NU6.3 value had been observed on testnet beforehand, so the tool asserted the flip rather than just reporting it.
- The Ironwood commitment tree went from absent to present, with a tree size of **4** — the first four notes ever added to the mainnet Ironwood pool, visible two blocks after the pool came into existence.
- No endpoint served stale pre-activation data after the boundary. The zec.rocks fleet crossed cleanly.

## Findings

1. **The legacy default endpoint is dead.** `mainnet.lightwalletd.com:9067` no longer resolves in DNS, but it is still referenced in older wallet configurations and setup guides. Anything pointed at it fails regardless of Ironwood.
2. **Regional sync lag is visible and transient.** Three of five endpoints briefly reported a block behind their own estimated tip pre-activation, and one did post-activation. Normal propagation, correctly distinguished from actual failure.
3. **Server self-reporting worked.** Every endpoint advertised `NU6.3 @ 3428143` via `GetLightdInfo` before activation, which allowed activation-aware checks without hardcoded heights.

## Method

Each endpoint is scanned with `ironwood-check endpoint <host:port>`, which runs, in order: TCP reach, TLS handshake with ALPN h2 (gRPC requires HTTP/2), `GetLightdInfo` (vendor, version, chain, branch, height, pending upgrade), a sync check (reported height vs the server's own estimated tip), a version-floor check against the community activation checklist (Zebra ≥ 6.2, Zaino ≥ 0.6, lightwalletd ≥ 0.5), `GetLatestTreeState` for the Ironwood commitment tree, and `GetBlock` at the tip for Ironwood chain metadata. Raw JSON for every scan in this report is committed under [`reports/data/`](data/).

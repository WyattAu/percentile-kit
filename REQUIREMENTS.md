# REQUIREMENTS.md: percentile-kit

## Measurement tier

| Crate | Tier | Why | MS items N/A |
|---|---|---|---|
| percentile-kit | T3 | The tracker records on every hot path (one relaxed fetch_add plus a slot store) | MS-7 (not distributed as a binary) |

All items not listed N/A apply at the T3 column of the measurement
standard (MS-1 is this declaration; gating where the column marks G,
advisory where it marks A).

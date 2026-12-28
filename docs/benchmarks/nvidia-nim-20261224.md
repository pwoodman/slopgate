# NVIDIA NIM and OpenCode retest — 24 December 2026

OpenCode was configured to use the NVIDIA-hosted `nvidia/nemotron-3.5-super-vl-120b-a12b` model through the `nvidia-nim-free/nemotron-super` provider and the installed SlopGate plugin. A live check of the persisted configuration connected to SlopGate and completed successfully. NVIDIA lists the model as a free preview; availability and pricing can change. The model runs on NVIDIA's infrastructure, not on the local GPU.

## Changes from the observed failures

- The scoped OpenCode plugin now briefly waits for its required MCP tools to finish connecting before its existing fail-closed readiness check. The first live run showed the check firing just before SlopGate connected.
- A named method can now be accompanied by matching complete line bounds. Mismatched and ambiguous partial bounds remain rejected. The model had supplied matching method names and bounds in a live trace.
- The paired runner now selects only cases supported by its interaction suite. An earlier `tile_wire` run could not execute that suite, so its MCP result is unverified rather than a quality failure.

## Paired retest

The corrected runner used the same input and prompt within each pair and alternated arm order. The MCP arm had staged public and interaction checks; the native arm was instructed not to run commands. The submitted versions were evaluated on public checks, 12 reserved checks, and scope. This is a small synthetic sample, with unequal access to tests during repair, and does not establish a general performance advantage.

| Case | MCP | Native |
| --- | --- | --- |
| `ribbon_sink` | Pass, 12/12 reserved | Pass, 12/12 reserved |
| `claim_desk` | Pass, 12/12 reserved | Fail, 3/12 reserved |
| `dispatch_lane` | Pass, 12/12 reserved | Pass, 12/12 reserved |
| `pair_meter` | Incomplete: OpenCode `empty-response` | Fail, 1/12 reserved |
| `roster` | Not attempted | Not attempted |

There were three complete pairs: MCP passed three and native passed two. The runner stopped at the incomplete fourth pair. In that trace, the staged verifier discarded an initializer-only change that did not improve the checks; subsequent edits depended on the discarded initializer and were rejected. This identifies a recovery opportunity, but does not establish that changing the verifier or preserving an unverified edit would help. The `empty-response` is a client/provider outcome and is not scored as a completed MCP repair.

Raw results and traces are under `target/repair-20261223-2344/nvidia-nim-final-setup/`; this generated directory may be removed by cleanup. The tested server binary SHA-256 is `44edb0c3486e147c6d84e03bf90b68ed860de0e42769365c9e910470bb5b8952` and the tested plugin SHA-256 is `81ea2a734521a3ad6f485b1551365bc9387e74b4821cc03409a06f40a77986f2`. The installed plugin was checked against the source after the run.

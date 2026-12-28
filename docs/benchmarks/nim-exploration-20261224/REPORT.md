# NVIDIA NIM exploration comparison

Model requested: `nvidia/nemotron-3.5-super-vl-120b-a12b`.
Server-reported model: `private/nvidia/nemotron-3.5-super-120b-a12b`.
SlopGate executable SHA-256: `36b79e4ed047fe427a9dc3129c320cd5786a2a293f0f5cd47e2489e9785e018a`.
Planned pairs: 12; completed arm attempts: 24; run complete: True.

Both arms received the same task and padded source. The MCP arm additionally received a real multi-file outline automatically and could call inspect and patch_exact. Both retained the same bounded native read and exact-edit tools. Public and reserved tests ran only afterward in WASI. This measures the combined routing, added context and optional MCP tools, not an isolated effect of outline quality.

| Case | Native | MCP |
| --- | --- | --- |
| tile_wire | Pass | Pass |
| ribbon_sink | Pass | Pass |
| claim_desk | public: AssertionError: KeyError not raised; reserved: AssertionError: KeyError not raised | public: AssertionError: KeyError not raised; reserved: AssertionError: KeyError not raised |
| dispatch_lane | Pass | Pass |
| pair_meter | Pass | Pass |
| roster | Pass | reserved: AssertionError: state after [('z', 0), ('a', 0)] expected ('z', 'a'), observed ('a', 'z') \| Step 2 \| Last state change operation at step 2 \| Before ('z',) \| Exp |
| parcel_board | public: AssertionError: Tuples differ: ('missing-17',) != ('Missing-17',); reserved: AssertionError: Tuples differ: ('unknown',) != ('UNKNOWN',) | public: AssertionError: Tuples differ: ('missing-17',) != ('Missing-17',); reserved: AssertionError: Tuples differ: ('unknown',) != ('UNKNOWN',) |
| sample_window | Pass | Pass |
| table_bookings | Pass | Pass |
| stock_transfer | Pass | public: AssertionError: ValueError not raised; reserved: ValueError: ('bad quantity', 1) |
| job_queue | Pass | Pass |
| frame_reader | Pass | Pass |

| Arm | PASS / attempts | Incomplete | Median seconds | Prompt tokens | Completion tokens | Missing usage |
| --- | --- | --- | --- | --- | --- | --- |
| native | 10 / 12 | 0 | 13.73 | 102038 | 6990 | 0 |
| mcp | 8 / 12 | 0 | 17.37 | 174730 | 6677 | 0 |

native model-selected tool calls: `{'read_file': 52, 'edit_file': 20}`.

mcp model-selected tool calls: `{'read_file': 55, 'edit_file': 18}`.

Matched pairs: both pass 8, both fail 2, native only 2, MCP only 0.

native delivered tool/evidence text: 48196 bytes across 12 attempts (not a token count).

mcp delivered tool/evidence text: 76355 bytes across 12 attempts (not a token count).

Reached the eight-request limit: pair_meter (native, PASS). The final saved candidate was still graded; a PASS does not imply the model finished its turn.

The fixtures are synthetic, previously used Python repairs with artificial padding; this is not a held-out production benchmark. One attempt per arm does not measure model variance. Token totals are provider-reported across requests, include repeated conversation history and are not a cost estimate. Failure details and individual traces are in the run directory.

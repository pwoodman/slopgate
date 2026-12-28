# Implementation decisions

- Retain one Rust executable with a shared CLI and MCP engine. Embed syntax grammars for predictable offline operation. This increases binary size. Project-specific semantic and behavioral validation still needs the appropriate tools.
- Keep the legacy catalog by default. Offer smaller discovery, text-only rendering and a separate Python repair profile by explicit environment settings. Discovery settings do not change trust policy.
- Check content even when timestamps are unchanged. File events alone can miss edits. Reuse declarations and session navigation only after validating state.
- Bind separate receipts to each exact command. Changed component policy can require more than one suite. Keep missing, partial and failed work visible. Reproduce Python failures on isolated copies of the old source and current tests when strict replay is selected.
- Use Windows job objects or Unix process groups for cleanup. Leave execution unverified when a required boundary cannot be enforced. A complete sandbox remains external.
- Keep native test workers opt-in and separate from installed clients. Browser engines, temporary SQL services and optional SDK downloads belong to test infrastructure.
- Preserve earlier model attempts separately from deterministic calibration. Compare matched trials and all-attempt costs. The repository benchmark with reference edits is a control. Test evidence and remaining work are in the [implementation report](docs/IMPLEMENTATION_STATUS.md).

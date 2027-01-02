# SlopGate 1.4.0

See [the release](https://github.com/pwoodman/slopgate/releases/tag/v1.4.0) for platform packages and SHA256SUMS. Each archive identifies its revision in COMMIT. See the [delivery procedure](docs/DELIVERY.md) for the build and verification steps.

## Historical Windows candidate

SlopGate 1.4.0-rc.2 is an unsigned private Windows x64 candidate built with MSVC.
Executable SHA-256 is `44edb0c3486e147c6d84e03bf90b68ed860de0e42769365c9e910470bb5b8952`.
Archive SHA-256 is `8c88f97e3628da714468bc73bb5b3f2640100a43f49729804c3da642c8d26676`.
The extraction check verified all 438 members, the executable self-test and three discovery profiles.
Review the 27 dependency entries without root notices before any redistribution.

Use the [RC2 results](docs/benchmarks/rc2/README.md) for performance, scoped repairs and limits.
The [evidence ledger](docs/benchmarks/rc2/ledger.json) records the executable, source, client and report hashes.
The earlier [RC1 behavior candidate](docs/benchmarks/behavior/README.md) remains available for comparison.
See [build history](BUILD_HISTORY.md) for previous candidates.

## Verify a local package

Run from the matching checkout with the tested binary in the release directory.
The packager checks the executable, launcher, source and report hashes before writing.

```sh
python install/bundle.py --rc2
python tests/bundle_smoke.py dist/slopgate-windows-x64-44edb0c3486e.zip
python install/source_bundle.py
```

# Ten successive changes to an inventory module

[The benchmark driver](../tests/live/evolution.py) measures how a solution
changes as its requirements grow. Ten rounds extend the same Python
`stock(events)` function from simple inventory updates through transfers,
request deduplication, undo and atomic batches. The driver is separate from
normal SlopGate verification and has no default agent or model.

## Reviewing a prompt

Use Python 3.12 or newer. This example prints the first four requirements
without starting an agent, running candidate code or opening a project.

```sh
python -I tests/live/evolution.py --prompt 4
```

## Running later in an isolated environment

Execution requires `--allow-execution`, a SlopGate binary built from this
checkout, a new output directory and one input mode. Both modes execute
candidate Python code with the runner's operating-system permissions.
Use trusted inputs inside a disposable environment without secrets.
Python isolated mode and temporary directories do not sandbox candidates.
Agent mode can also spend model credits or use local hardware, depending on
the command you supply.

**Replay saved versions** by putting the complete Python source for each
round in `01.py` through `10.py` in a single directory. Each version must be
self-contained. Only the SlopGate CLI and the Python grader are invoked.

```sh
python -I tests/live/evolution.py --allow-execution --binary /path/to/slopgate --out /new/results --snapshots /path/to/versions
```

**Evaluate an agent** by supplying its executable and arguments after
`--agent`. Use an absolute executable path. The command receives the cumulative
specification on standard input. It must edit `stock.py` in its working
directory and exit successfully. Each round starts with the preceding
solution. The driver copies no agent session state or grader files into
that working directory. This interface accepts a noninteractive wrapper
for an existing agent.

```sh
python -I tests/live/evolution.py --allow-execution --binary /path/to/slopgate --out /new/results --agent /path/to/agent-wrapper
```

## Interpreting results

The driver starts a fresh SlopGate task for each round and records the
architecture of the resulting source. It evaluates the new cases and
all previous cases against that version. The per-round candidate process
has a ten-second timeout. The agent command has a ten-minute timeout.

- `01.py` through `10.py` preserve solutions for later replay.
- `steps.jsonl` stores one record per completed round, including source hash,
  passed and failed case IDs, newly regressed cases, runtime errors and
  architecture metrics. A failed agent command or infrastructure error
  interrupts the run and leaves earlier records in place.
- `report.json` summarizes a completed sequence. A round can pass the new
  feature and regress an older one. A timeout or invalid runner result
  counts as a failed round and is identified by `runner_error`.
- Exit code zero on an execution run requires all ten rounds to pass all
  applicable cases. The benchmark creates no SlopGate acceptance receipt.

Compare the same prompts and grader revision across agents. Report the
number of fully passing rounds, any regressions and the architecture trend
separately. A single-file task can reveal growing function complexity and
duplication but cannot measure cross-module coupling. This is a local
exercise inspired by [SlopCodeBench](https://arxiv.org/abs/2603.24755).
Results are specific to these cases and cannot be compared with its leaderboard.

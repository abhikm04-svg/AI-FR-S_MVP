# aifrs-quant

The deterministic half of AIFRS in Rust: goal profiles, screening and scoring, portfolio construction,
the backtest against a policy benchmark, the goal simulation, the walk-forward check and the
out-of-sample run. It does no I/O, so the backend passes prices in and gets results out.

| Step | Call |
|---|---|
| Fix unit splits in a downloaded series | `metrics::adjust_unit_changes` |
| Drop funds that do not suit a goal portfolio | `scoring::is_investable_fund` |
| Metrics for the whole universe | `asset::compute_universe_metrics` |
| Goal, risk band and screen | `goals::resolve_goal`, `screen::risk_cap_pct`, `screen::screen_for_goal` |
| Shortlist, or the message when nothing passed | `screen::shortlist`, `screen::no_match_message` |
| Everything after that | `backtester::analyse` |

`models` serialises to the same JSON as the Python backend's Pydantic models.

## Agreement with Python

`parity/generate.py` runs the existing Python code on fixed inputs and records its answers in
`tests/fixtures/parity.json`; `tests/parity.rs` must reproduce them. Text, dates, counts and picks have to be
identical, and numbers have to agree to within 1e-9. NumPy's random stream (`default_rng`: SeedSequence and
PCG64) is reproduced exactly, so the simulation draws the same paths and is not merely similar.

The only allowances:

- `assumed_return_pct` may differ by 0.01. A capped return equals its ceiling, say 9.575%, up to the last
  binary digit, and that digit decides which way it rounds.
- Holdings of equal weight may be listed in a different order. Python orders them by that same last digit;
  Rust orders them by asset class and score.
- Python leaves two orders to chance: the classes in an adjusted mix (a set) and tied walk-forward scores (an
  unstable sort). The generator pins both to the order Rust always uses.

After changing the Python rules, regenerate and follow up in Rust:

```bash
python AIFRS_Windows/quant/parity/generate.py    # needs backend/requirements.txt, takes about 15 seconds
cd AIFRS_Windows/quant && cargo test
```

CI runs the tests on Windows, requires every line to be covered, and regenerates the answers from the current
Python code.

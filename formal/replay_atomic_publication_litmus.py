"""Replay named publication litmus obligations; reject missing/unknown results."""
from pathlib import Path
import subprocess
import sys
model = Path(__file__).with_name("atomic_publication_litmus.smt2")
names = """release_acquire_forbids_stale release_acquire_payload_exact published_read_success_feasible relaxed_publish_stale_witness relaxed_observe_stale_witness initial_flag_read_stale_witness writer_order_removed_mutation reader_order_removed_mutation coherence_removed_mutation""".split()
want = [item for i, name in enumerate(names) for item in (name, "unsat" if i < 2 else "sat")]
p = subprocess.run(["z3", "-smt2", str(model)], capture_output=True, text=True, timeout=60, check=True)
if p.stderr or p.stdout.splitlines() != want:
    print(p.stdout, p.stderr, file=sys.stderr)
    raise RuntimeError("unexpected publication proof transcript")
print(p.stdout, end="")
print("ATOMIC_PUBLICATION_LITMUS_PASS 2 UNSAT 7 SAT")

"""Distinguish probe success, selection and replanning in the v2 receipt."""
import json
import sys
from pathlib import Path

directory = Path(__file__).resolve().parents[1] / "lean_distillation"
sys.path.insert(0, str(directory))
from rfc_diff_vectors import build_large_and_compositional_vectors

receipt = json.loads((directory / "rfc_diff_vectors.json").read_text())
vs = [v for v in receipt["vectors"] if v["lean"].get("single_member_status") == "OK"]
assert len(vs) == 14 and {v["lean"]["checkpoint_count"] for v in vs} == {1}
assert max(v["expected_payload_len"] for v in vs) == 3272

print("""import Upigz.EndToEnd
open Upigz.MultiMemberPlan Upigz.EndToEnd
""")
for v in build_large_and_compositional_vectors():
    if v.fake_hdr_offset is None:
        continue
    print(f"""#eval show String from
  let bs : List UInt8 := {list(v.data)}
  let plan := buildMemberChunkPlan bs 10 0 {v.chunk_bytes}
  let probe := (probeHeaderCandidate bs {v.fake_hdr_offset}).isSome
  let once := (reconcileTypedChunkPlanLoop 1 bs 80 4 {v.chunk_bytes} plan).isSome
  s!"{v.name} offset={v.fake_hdr_offset} probe={{probe}} selected={{repr plan.nextHeaderCandidate}} oneRound={{once}}"
""")

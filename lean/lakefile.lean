import Lake
open Lake DSL

package upigzSpec where
  leanOptions := #[
    ⟨`maxHeartbeats, .ofNat 200000⟩
  ]

require mathlib from git
  "https://github.com/leanprover-community/mathlib4" @ "v4.35.0-rc2"

-- lean-zip's LZ77 symbol algebra, vendored at kim-em/lean-zip 2f7a63f (Apache-2.0):
-- Zip/Spec/LZ77.lean has no imports, so it builds on core Lean alone
lean_lib Zip where
  roots := #[`Zip.Spec.LZ77]

@[default_target]
lean_lib Upigz where
  roots := #[
    `Upigz.BitPack,
    `Upigz.Speculative,
    `Upigz.Composition,
    `Upigz.TokenReplay,
    `Upigz.RingLinear,
    `Upigz.BackwardPhi,
    `Upigz.StreamIntegrity,
    `Upigz.Wave5Composition,
    `Upigz.BitDecoder,
    `Upigz.Huffman,
    `Upigz.CostSemantics,
    `Upigz.BoundaryDiscovery,
    `Upigz.MultiMemberPlan,
    `Upigz.CheckpointEncoder,
    `Upigz.RingReplay,
    `Upigz.ParallelSchedule,
    `Upigz.EndToEnd,
    `Upigz.ScheduledDecode,
    `Upigz.IndependentSpec
  ]
  leanOptions := #[
    ⟨`autoImplicit, false⟩,
    ⟨`relaxedAutoImplicit, false⟩
  ]

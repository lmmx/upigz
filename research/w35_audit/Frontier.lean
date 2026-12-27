import Upigz.MultiMemberPlan
import Upigz.RingReplay
import Upigz.ParallelSchedule
import Upigz.BoundaryDiscovery
import Upigz.EndToEnd

/-! Independent audit of the handoff from speculative jobs to a genuine cursor.
    No finder success, valid-plan, or global output premise. -/
set_option autoImplicit false
set_option relaxedAutoImplicit false

namespace W35Audit

open Deflate.Spec Upigz.Speculative Upigz.Composition Upigz.BitDecoder
open Upigz.BoundaryDiscovery Upigz.EndToEnd

abbrev Bytes := List UInt8
abbrev Symbols := List LZ77Symbol
abbrev decoder (bs : Bytes) := (rfc1951BlockDecoder bs).toBlockDecoder
abbrev Report := Option (Nat × Bool × Symbols)
abbrev Parts := Option (Nat × List Symbols)

/-- A slot can carry an error. The list order need not be completion order. -/
structure Slot where
  start : Nat
  stop : Nat
  report : Report

/-- Local obligation only at reachable, forward jobs. A failure on a
    truncated worker view cannot by itself discharge the failure case. -/
def Reliable (bs : Bytes) (root : Nat) (s : Slot) : Prop :=
  isTrueBoundary (decoder bs) root s.start → s.start < s.stop →
    s.report = decodeUntilStop (decoder bs) s.start s.stop

theorem fromView {view bs : Bytes} {start stop e root : Nat} {fin : Bool} {xs : Symbols}
    (localRun : decodeUntilStop (decoder view) start stop = some (e, fin, xs))
    (same : bitEqFrom view bs start e) :
    Reliable bs root ⟨start, stop, some (e, fin, xs)⟩ :=
  fun _ _ => (decodeUntilStop_suffix_only same localRun).symm

def splice (r : Report) (k : Nat → Parts) : Parts :=
  match r with
  | none => none
  | some (q, true, xs) => some (q, [xs])
  | some (q, false, xs) => (k q).map fun (e, css) => (e, xs :: css)

/-- Close gaps by parsing. Skip crossed, stale or non-forward slots, and
    discard everything after final. A zero-work gap can add an empty list. -/
def drain (bs : Bytes) : List Slot → Nat → Parts
  | [], p => (decodeDeflateStream bs p).map fun (e, xs) => (e, [xs])
  | s :: ss, p =>
    splice (decodeUntilStop (decoder bs) p s.start) fun q =>
      if q = s.start ∧ q < s.stop then splice s.report (drain bs ss)
      else drain bs ss q

def flat (r : Parts) : Option (Nat × Symbols) :=
  r.map fun (e, css) => (e, css.flatten)

private theorem advance {bs : Bytes} {root p : Nat} (stop : Nat)
    (hp : isTrueBoundary (decoder bs) root p) (k : Nat → Parts)
    (hk : ∀ q, isTrueBoundary (decoder bs) root q →
      flat (k q) = decodeDeflateStream bs q) :
    flat (splice (decodeUntilStop (decoder bs) p stop) k) = decodeDeflateStream bs p := by
  rw [decodeDeflateStreamLoop_eq_decodeUntilStop bs p stop]
  unfold decoder at *
  cases h : decodeUntilStop (rfc1951BlockDecoder bs).toBlockDecoder p stop with
  | none => rfl
  | some t =>
    obtain ⟨q, f, xs⟩ := t
    cases f with
    | true => simp [flat, splice]
    | false =>
      dsimp only
      rw [← hk q (decodeUntilStop_boundary_spec _ _ _ _ _ _ hp h).1]
      cases hq : k q <;> simp [splice, flat, hq]

/-- Exact cursor, ordered symbol partition, and rejection. Spurious
    reports need no specification, even when locally successful. -/
theorem drain_exact {bs : Bytes} {root p : Nat} (ss : List Slot)
    (jobs : ∀ s ∈ ss, Reliable bs root s)
    (hp : isTrueBoundary (decoder bs) root p) :
    flat (drain bs ss p) = decodeDeflateStream bs p := by
  induction ss generalizing p with
  | nil => cases h : decodeDeflateStream bs p <;> simp [drain, flat, h]
  | cons s ss ih =>
    have rest := fun q hq => ih (p := q) (fun j hj => jobs j (List.mem_cons_of_mem _ hj)) hq
    rw [drain]
    apply advance s.start hp
    intro q hq
    by_cases hit : q = s.start ∧ q < s.stop
    · rw [ite_eq_left hit]
      obtain ⟨rfl, forward⟩ := hit
      rw [jobs s List.mem_cons_self hq forward]
      exact advance s.stop hq _ rest
    · rw [ite_eq_right hit]
      exact rest q hq

/-- History sufficiency, independent of the byte values and the answer. -/
def Fits : Nat → Symbols → Prop
  | _, [] => True
  | n, .literal _ :: xs => Fits (n + 1) xs
  | n, .reference l d :: xs => d ≠ 0 ∧ d ≤ n ∧ Fits (n + l) xs
  | _, .endOfBlock :: _ => False

theorem fits_resolves (xs : Symbols) (h : Bytes) (ok : Fits h.length xs) :
    ∃ out, resolveLZ77 xs h = some out := by
  induction xs generalizing h with
  | nil => exact ⟨h, rfl⟩
  | cons x xs ih =>
    cases x with
    | endOfBlock => cases ok
    | literal b =>
      rw [resolveLZ77_literal]
      apply ih
      simpa [Fits] using ok
    | reference l d =>
      obtain ⟨hd, hn, hr⟩ := ok
      rw [resolveLZ77_reference_valid _ _ _ _ hd hn]
      apply ih
      simpa using hr

def observe (h : Bytes) (r : Parts) : Option (Nat × Bytes) :=
  (flat r).bind fun (e, xs) =>
    (resolveLZ77 xs h).map fun out => (e, out.drop h.length)

/-- A successful reference parse on ONE carrier suffices for any other
    carrier agreeing exactly on the consumed bit interval. -/
theorem prefix_result {a : Bytes} {p e : Nat} {xs : Symbols} (h : Bytes)
    (parse : decodeDeflateStream a p = some (e, xs)) (ok : Fits h.length xs) :
    ∃ payload, resolveLZ77 xs h = some (h ++ payload) ∧
      ∀ (b : Bytes) (ss : List Slot) (root : Nat), bitEqFrom a b p e →
        isTrueBoundary (decoder b) root p →
        (∀ s ∈ ss, Reliable b root s) →
        observe h (drain b ss p) = some (e, payload) := by
  obtain ⟨out, hout⟩ := fits_resolves xs h ok
  obtain ⟨payload, rfl⟩ := resolveLZ77_extends _ _ _ hout
  refine ⟨payload, hout, ?_⟩
  intro b ss root same hp jobs
  obtain ⟨r, run⟩ := (runWithBoundedRetry_eq_decodeDeflateStream a 0 p
    (a.length * 8) e [] xs (Nat.le_refl _)).mp parse
  have cut := runWithBoundedRetry_eq_decodeUntilStop (decoder a) 0 p (a.length * 8) []
  rw [run, Option.map_some] at cut
  have transfer := decodeUntilStop_suffix_only same cut.symm
  have exactB := decodeDeflateStreamLoop_eq_decodeUntilStop b p (a.length * 8)
  rw [transfer] at exactB
  unfold observe
  rw [drain_exact ss jobs hp, exactB]
  simp [hout]

def raw (bs : Bytes) (p : Nat) (h : Bytes) : Option (Nat × Bytes) :=
  (decodeDeflateStream bs p).bind fun (e, xs) =>
    (resolveLZ77 xs h).map fun out => (e, out.drop h.length)

theorem same_final_and_end :
    raw [99,3,0] 0 [] = some (18, [6]) ∧
    raw [99,3,0] 8 [] = some (18, []) ∧
    raw [99,3,0] 16 [] = none := by decide +kernel

theorem short_overlap :
    raw [3,2,0] 0 [] = none ∧
    raw [3,2,0] 0 [65] = some (22, [65,65,65]) ∧
    raw [3,2,0] 0 [66] = some (22, [66,66,66]) := by decide +kernel

theorem local_failure_can_extend :
    raw [3] 0 [] = none ∧ raw [3,0] 0 [] = some (10, []) ∧
    raw [3,252] 0 [] = some (10, []) := by decide +kernel

theorem count_policy :
    raw [5,221,129,8,0,0,0,0,32,182,253,165,126,17,1] 0 [] = some (113,[65]) ∧
    raw [5,222,129,8,0,0,0,0,32,182,253,165,126,18,1] 0 [] = none ∧
    raw [5,223,129,8,0,0,0,0,32,182,253,165,126,19,1] 0 [] = none := by decide +kernel

theorem length_alias :
    raw [115,28,249,0,0] 0 [] = some (36, List.replicate 259 65) ∧
    raw [115,28,5,0] 0 [] = some (31, List.replicate 259 65) := by decide +kernel

theorem zero_members (path : W5DispatchPath) (find : Bytes → List Nat) :
    decodeStreamSpeculative path find [] = some [] := by
  rw [decodeStreamSpeculative]
  rfl

open Upigz.TokenReplay Upigz.RingReplay Upigz.ParallelSchedule Upigz.StreamIntegrity

/-- Construct logical queue entries by executing ring replay on the actual
    retained chunks. Keep all successful entries preceding an error. -/
def stage (limit : Nat) : List Symbols → Bytes → List (Option Bytes)
  | [], _ => []
  | c :: cs, ring =>
    let (lits, cmds) := encodeSymbols c
    match replayTokensOnRing window limit (lits ++ List.replicate 8 0) cmds ring [] with
    | none => [none]
    | some (r, seg) => some seg :: stage limit cs r

def collect : List (Option Bytes) → Option Bytes
  | [] => some []
  | none :: _ => none
  | some b :: rest => (collect rest).map (b ++ ·)

theorem stage_exact {limit : Nat} (bound : window ≤ limit)
    (cs : List Symbols) (r h : Bytes) (sync : RingSync window r h)
    (eob : ∀ x ∈ cs.flatten, x ≠ .endOfBlock)
    (dist : distsWithinLZ77 window cs.flatten) :
    collect (stage limit cs r) =
      (resolveLZ77 cs.flatten h).map (fun out => out.drop h.length) := by
  induction cs generalizing r h with
  | nil => simp [stage, collect]
  | cons c cs ih =>
    rw [List.flatten_cons] at eob dist ⊢
    have hd : distsWithinLZ77 window c :=
      fun l d hm => dist l d (List.mem_append_left _ hm)
    have step := replayTokensOnRing_sync_eq_resolveLZ77 window limit bound c r h sync hd
    rw [resolveLZ77_append_eobFree c _ _ (fun x hx => eob x (List.mem_append_left _ hx))]
    cases hr : resolveLZ77 c h with
    | none =>
      simp only [hr] at step
      simp only [stage, step, collect, Option.bind_none, Option.map_none]
    | some out =>
      simp only [hr] at step
      obtain ⟨r', seg, hs, rfl, sync'⟩ := step
      have tail := ih r' _ sync' (fun x hx => eob x (List.mem_append_right _ hx))
        (fun l d hm => dist l d (List.mem_append_right _ hm))
      simp only [stage, hs, collect, tail, Option.bind_some]
      cases hrest : resolveLZ77 cs.flatten (h ++ seg) with
      | none => rfl
      | some out =>
        obtain ⟨ys, rfl⟩ := resolveLZ77_extends _ _ _ hrest
        simp [List.append_assoc]

private theorem collect_error (xs : List (Option Bytes)) (i : Nat)
    (bad : xs[i]? = some none) : collect xs = none := by
  induction xs generalizing i with
  | nil => simp at bad
  | cons x xs ih =>
    cases x with
    | none => rfl
    | some a =>
      cases i with
      | zero => simp at bad
      | succ i => simp [collect, ih i (by simpa using bad)]

private theorem collect_good (xs : List Bytes) :
    collect (xs.map some) = some xs.flatten := by
  induction xs with
  | nil => rfl
  | cons b bs ih => simp [collect, ih]

def published (st : PipeState) : Option Bytes :=
  if st.failed then none else some st.published.flatten

private theorem published_collect {cfg : PipeConfig} {st : PipeState}
    (steps : PipeSteps cfg initState st) (done : isTerminal cfg st) :
    published st = collect cfg.chunks := by
  have inv := pipeInv_steps (pipeInv_init _) steps
  cases hf : st.failed with
  | true =>
    obtain ⟨i, bad⟩ := inv.failed_witness hf
    rw [collect_error _ i bad]
    simp [published, hf]
  | false =>
    have hw := done.resolve_left (by simp [hf])
    have sound := inv.published_sound
    rw [hw, List.take_length] at sound
    change st.published.map some = cfg.chunks at sound
    rw [← sound, collect_good]
    simp [published, hf]

/-- Link the actual typed plan to scheduler observations via token replay.
    No hypothesis identifying the queue with the right output. -/
theorem typed_terminal {bs : Bytes} {hdr retries size e limit : Nat}
    {blocks : List (BlockType × Symbols)}
    (plan : planAndDecodeTypedMember bs hdr retries size = some (e, blocks))
    (bound : window ≤ limit) (cap : Nat) (pos : 1 ≤ cap) (st : PipeState)
    (steps : PipeSteps ⟨cap, pos, stage limit (blocks.map Prod.snd) []⟩ initState st)
    (done : isTerminal ⟨cap, pos, stage limit (blocks.map Prod.snd) []⟩ st)
    (path : W5DispatchPath) :
    (published st).map (fun out => (out, st.foldedCrc, st.foldedIsize)) =
      replayTypedBlocksWithMode path blocks := by
  have spec := planAndDecodeTypedMember_spec bs hdr retries size
  rw [plan] at spec
  obtain ⟨_, facts⟩ := spec
  have pub := published_collect steps done
  have inv := pipeInv_steps (pipeInv_init _) steps
  rw [replayTypedBlocksWithMode_eq_resolveLZ77 path blocks
    (fun b hb => (facts b hb).1) (fun b hb => (facts b hb).2)]
  have good : ∀ s ∈ (blocks.map Prod.snd).flatten,
      s ≠ .endOfBlock ∧ (∀ l d, s = .reference l d → d ≤ window) := by
    intro s hs
    obtain ⟨c, hc, hm⟩ := List.mem_flatten.mp hs
    obtain ⟨b, hb, rfl⟩ := List.mem_map.mp hc
    exact ⟨(facts b hb).1 s hm, fun l d he => (facts b hb).2 l d (he ▸ hm)⟩
  have rep := stage_exact bound (blocks.map Prod.snd) [] [] (RingSync.nil window)
    (fun s hs => (good s hs).1) (fun l d hm => (good _ hm).2 l d rfl)
  simp only [List.length_nil, List.drop_zero] at rep
  change published st = collect (stage limit (blocks.map Prod.snd) []) at pub
  have exactOut : published st = resolveLZ77 (blocks.map Prod.snd).flatten [] := by
    rw [pub, rep]
    cases resolveLZ77 (blocks.map Prod.snd).flatten [] <;> rfl
  rw [← exactOut, inv.crc_sound, inv.isize_sound]
  unfold published
  split <;> rfl

/-- Connection to the abstract scheduler without assuming a list of correct
    output chunks. CRC and size describe exactly what has been published,
    including on a failing run. -/
theorem terminal_exact {bs : Bytes} {root p e limit : Nat} {ss : List Slot}
    {cs : List Symbols} (h r : Bytes) (sync : RingSync window r h)
    (hp : isTrueBoundary (decoder bs) root p) (jobs : ∀ s ∈ ss, Reliable bs root s)
    (parts : drain bs ss p = some (e, cs)) (bound : window ≤ limit)
    (cap : Nat) (pos : 1 ≤ cap) (st : PipeState)
    (steps : PipeSteps ⟨cap, pos, stage limit cs r⟩ initState st)
    (done : isTerminal ⟨cap, pos, stage limit cs r⟩ st) :
    (published st).map (fun out => (e, out)) = raw bs p h ∧
    st.foldedCrc = crc32 st.published.flatten ∧
    st.foldedIsize = isize st.published.flatten := by
  have inv := pipeInv_steps (pipeInv_init _) steps
  refine ⟨?_, inv.crc_sound, inv.isize_sound⟩
  have parse := (drain_exact ss jobs hp).symm
  rw [parts] at parse
  change decodeDeflateStream bs p = some (e, cs.flatten) at parse
  obtain ⟨_, run⟩ := (runWithBoundedRetry_eq_decodeDeflateStream bs 0 p
    (bs.length * 8) e [] cs.flatten (Nat.le_refl _)).mp parse
  have cut := runWithBoundedRetry_eq_decodeUntilStop (decoder bs) 0 p (bs.length * 8) []
  rw [run, Option.map_some] at cut
  have rep := stage_exact bound cs r h sync
    (decodeUntilStop_eobFree _ _ _ _ _ _ cut.symm)
    (decodeUntilStop_distsValid _ _ _ _ _ _ cut.symm)
  have pub := published_collect steps done
  rw [pub, rep, raw, parse]
  simp only [Option.bind_some]
  cases resolveLZ77 cs.flatten h <;> rfl

/-- An arbitrary root makes "genuine" vacuous. The very same offset
    is unreachable from the actual root. -/
theorem root_matters :
    isTrueBoundary (decoder [99,3,0]) 8 8 ∧
    ¬ isTrueBoundary (decoder [99,3,0]) 0 8 := by
  refine ⟨.base, fun bad => ?_⟩
  have only : ∀ p, isTrueBoundary (decoder [99,3,0]) 0 p → p = 0 := by
    intro p h
    induction h with
    | base => rfl
    | step _ hs ih =>
      rw [ih] at hs
      have fin : (decoder [99,3,0]).step 0 = some (18, true, .fixed, [.literal 6]) := rfl
      rw [fin] at hs
      cases hs
  exact absurd (only _ bad) (by decide)

/-- The prior error is invisible to a check of just the last slot. -/
theorem extinction_can_hide_failure :
    let c : Symbols := [.reference 3 1, .literal 65]
    (resolve (liftSyms 1 c) (initWindow 1)).map (List.take 1 ∘ List.reverse) =
      some [.byte 65] ∧ resolveLZ77 c [] = none := by decide +kernel

theorem padding_needs_a_count :
    replayTokens [] [.litOnly 1] [] = none ∧
    replayTokens (List.replicate 8 0) [.litOnly 1] [] = some [0] := by decide +kernel

theorem order_matters :
    let a : WindowMap 1 := ⟨fun _ => .byte 65⟩
    let b : WindowMap 1 := ⟨fun _ => .byte 66⟩
    (b.comp a).applyList [0] = some [66] ∧
    (a.comp b).applyList [0] = some [65] := by decide +kernel

theorem incomplete_member :
    decodeGzipMemberOne [31,139,8,0,0,0,0,0,0,255,5,128,129,8,0,0,0,128,
      216,246,151,58,4,139,158,217,211,1,0,0,0] = none := by decide +kernel

/-- Direct instantiation for ideal local workers. At interior starts their
    results (including errors) play no role in the proof. -/
def launch (b : Bytes) (job : Nat × Nat) : Slot :=
  ⟨job.1, job.2, decodeUntilStop (decoder b) job.1 job.2⟩

theorem scheduled_prefix {a : Bytes} {p e : Nat} {xs : Symbols} (h : Bytes)
    (parse : decodeDeflateStream a p = some (e, xs)) (ok : Fits h.length xs) :
    ∃ payload, resolveLZ77 xs h = some (h ++ payload) ∧
      ∀ (b : Bytes) (jobs : List (Nat × Nat)) (root : Nat), bitEqFrom a b p e →
        isTrueBoundary (decoder b) root p →
        ∃ cs, drain b (jobs.map (launch b)) p = some (e, cs) ∧
        ∀ (limit cap : Nat) (pos : 1 ≤ cap) (r : Bytes) (st : PipeState),
          window ≤ limit → RingSync window r h →
          PipeSteps ⟨cap, pos, stage limit cs r⟩ initState st →
          isTerminal ⟨cap, pos, stage limit cs r⟩ st →
          st.failed = false ∧ st.published.flatten = payload ∧
          st.foldedCrc = crc32 payload ∧ st.foldedIsize = isize payload := by
  obtain ⟨payload, hout, universal⟩ := prefix_result h parse ok
  refine ⟨payload, hout, ?_⟩
  intro b jobs root same hp
  have ready : ∀ s ∈ jobs.map (launch b), Reliable b root s := by
    intro s hs
    obtain ⟨j, _, rfl⟩ := List.mem_map.mp hs
    exact fun _ _ => rfl
  have obs := universal b _ root same hp ready
  have hr : raw b p h = some (e, payload) := by
    unfold observe at obs
    rw [drain_exact _ ready hp] at obs
    exact obs
  cases hd : drain b (jobs.map (launch b)) p with
  | none => rw [hd] at obs; cases obs
  | some pair =>
    obtain ⟨q, cs⟩ := pair
    rw [hd] at obs
    have hq : q = e := by
      simp only [observe, flat, Option.map_some, Option.bind_some] at obs
      cases hv : resolveLZ77 cs.flatten h <;> simp [hv] at obs
      exact obs.1
    subst q
    refine ⟨cs, rfl, ?_⟩
    intro limit cap pos r st bound sync steps done
    obtain ⟨pub, crc, sz⟩ := terminal_exact h r sync hp ready hd bound cap pos st steps done
    rw [hr] at pub
    cases hf : st.failed <;> simp [published, hf] at pub
    exact ⟨rfl, pub, by rw [crc, pub], by rw [sz, pub]⟩

open Upigz.MultiMemberPlan

/-- The earlier vector probes byte 15 in isolation. The scan begins at
    10 + 8 and its first candidate in the concatenation is the real one. -/
theorem scan_skips_example :
    (buildMemberChunkPlan (embeddedFakeHeaderMember ++ vectorMember1) 10 0 16).nextHeaderCandidate
      = some 48 := by decide +kernel

def nestedPayload : Bytes := List.replicate 12 0 ++ vectorMember1

def nested : Bytes :=
  [31,139,8,0,0,0,0,0,0,255] ++ encodeStoredBlock false nestedPayload ++ [3,0] ++
    encodeTrailer (crc32 nestedPayload) (isize nestedPayload)

/-- Select a real decoy, overshoot it with a nonfinal block, force a
    replan, then consume a final fixed block ending at bit 426. -/
theorem replan_exercised :
    let plan := buildMemberChunkPlan nested 10 0 16
    plan.nextHeaderCandidate = some 27 ∧ plan.boundedByCandidate = true ∧
    plan.starts = [208] ∧
    (decodeUntilStop (decoder nested) 80 208).map (fun t => (t.1, t.2.1)) =
      some (416, false) ∧
    (reconcileChunkPlanLoop 1 nested 80 16 plan).isSome = false ∧
    (reconcileChunkPlanLoop 2 nested 80 16 plan).map Prod.fst = some 426 ∧
    decodePlannedMember nested 16 = some (nestedPayload, []) := by decide +kernel

theorem typed_replan :
    let plan := buildMemberChunkPlan nested 10 0 16
    (reconcileTypedChunkPlanLoop 1 nested 80 4 16 plan).isSome = false ∧
    (planAndDecodeTypedMember nested 10 4 16).map
      (fun t => (t.1, t.2.map Prod.fst)) = some (426, [.stored, .fixed]) ∧
    decodeMemberCompositional .w5SplitDirect2T 4 16 nested =
      some (nestedPayload, []) := by decide +kernel

/-- A valid one-byte member followed by a match with no history.
    The second trailer matches AAA if the previous A leaks across. -/
def firstA : Bytes :=
  [31,139,8,0,0,0,0,0,0,255,115,4,0,139,158,217,211,1,0,0,0]

def needsA : Bytes :=
  [31,139,8,0,0,0,0,0,0,255,3,2,0,167,49,160,102,3,0,0,0]

theorem reset_separates :
    decodeGzipMemberOne (firstA ++ needsA) = some ([65], needsA) ∧
    decodeGzipMemberOne needsA = none ∧
    raw needsA 80 [65] = some (102, [65,65,65]) ∧
    needsA.drop 13 = encodeTrailer (crc32 [65,65,65]) 3 ∧
    ∀ (path : W5DispatchPath) (retries size : Nat),
      decodeStreamCompositional path retries size (firstA ++ needsA) = none := by
  refine ⟨by decide +kernel, by decide +kernel, by decide +kernel, by decide +kernel, ?_⟩
  intro path retries size
  rw [decodeStreamCompositional_eq_rfc1952]
  decide +kernel

open Upigz.BackwardPhi Upigz.CheckpointEncoder

/-- Force the second 4 KiB checkpoint, then follow a distance-one
    reference back across it. One initial marker keeps evaluation small. -/
theorem cross_checkpoint :
    let xs : Symbols := [.literal 65] ++ List.replicate 16 (.reference 258 1) ++
      [.reference 3 1]
    let tbl := encodeCheckpoints4K 1 xs
    tbl.checkpoints = [⟨0,1⟩, ⟨17,4130⟩] ∧
    selectCheckpoint 1 tbl.checkpoints 4132 = ⟨17,4130⟩ ∧
    traceBackCheckedWithCheckpoints (initWindow 1) tbl 4132 = some (.byte 65) ∧
    traceBackCheckedWithCheckpoints (initWindow 1) tbl 4133 = none := by decide +kernel

end W35Audit
#print axioms W35Audit.typed_terminal

#print axioms W35Audit.prefix_result
#print axioms W35Audit.terminal_exact
#print axioms W35Audit.root_matters
#print axioms W35Audit.incomplete_member
#print axioms W35Audit.scheduled_prefix
#print axioms W35Audit.replan_exercised

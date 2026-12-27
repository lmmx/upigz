import Lean
import Lean.Util.CollectAxioms
import Upigz.BitPack
import Upigz.Speculative
import Upigz.Composition
import Upigz.TokenReplay
import Upigz.RingLinear
import Upigz.BackwardPhi
import Upigz.StreamIntegrity
import Upigz.Wave5Composition
import Upigz.BitDecoder
import Upigz.Huffman
import Upigz.CostSemantics
import Upigz.BoundaryDiscovery
import Upigz.MultiMemberPlan
import Upigz.CheckpointEncoder
import Upigz.RingReplay
import Upigz.ParallelSchedule
import Upigz.EndToEnd
import Upigz.ScheduledDecode
import Upigz.IndependentSpec

open Lean Meta

private def hasSubstr (s sub : String) : Bool :=
  (s.splitOn sub).length > 1

private def isHelperName (n : Name) : Bool :=
  let s := n.toString
  hasSubstr s "._" ||
  hasSubstr s ".proof_" ||
  hasSubstr s ".match_" ||
  hasSubstr s ".eq_" ||
  hasSubstr s ".rec" ||
  hasSubstr s ".casesOn" ||
  hasSubstr s ".noConfusion" ||
  hasSubstr s ".below" ||
  hasSubstr s ".brecOn" ||
  hasSubstr s ".binductionOn" ||
  hasSubstr s ".induct" ||
  hasSubstr s ".sizeOf" ||
  hasSubstr s ".inj" ||
  hasSubstr s ".ctorIdx" ||
  hasSubstr s ".toCtorIdx" ||
  hasSubstr s ".ofNat" ||
  hasSubstr s ".mk.inj" ||
  s.endsWith ".unsafeRec" ||
  s.endsWith ".elim" ||
  isPrivateName n

private def isUpigzDecl (n : Name) : Bool :=
  match n.getRoot with
  | `Upigz => true
  | _ => false

private def kindOf (ci : ConstantInfo) : String :=
  match ci with
  | .axiomInfo _ => "axiom"
  | .defnInfo _ => "def"
  | .thmInfo _ => "theorem"
  | .opaqueInfo _ => "opaque"
  | .quotInfo _ => "quot"
  | .inductInfo _ => "inductive"
  | .ctorInfo _ => "ctor"
  | .recInfo _ => "recursor"

private def isMathlibModule (modName : Name) : Bool :=
  modName.getRoot == `Mathlib

private def jsonEscape (s : String) : String :=
  let s := s.replace "\\" "\\\\"
  let s := s.replace "\"" "\\\""
  let s := s.replace "\n" "\\n"
  let s := s.replace "\r" "\\r"
  let s := s.replace "\t" "\\t"
  s

private def jsonArrayStr (xs : Array String) : String :=
  "[" ++ String.intercalate ", " (xs.toList.map fun x => s!"\"{jsonEscape x}\"") ++ "]"

private def trimStr (s : String) : String :=
  s.trimAscii.toString

def runAudit (outDir : System.FilePath) (prefixName : String) : MetaM Unit := do
  let env ← getEnv
  let mut names : Array Name := #[]
  for modIdx in [:env.header.moduleNames.size] do
    let mname := env.header.moduleNames[modIdx]!
    if mname.getRoot == `Upigz then
      let mdata := env.header.moduleData[modIdx]!
      for c in mdata.constNames do
        if isUpigzDecl c && !isHelperName c then
          names := names.push c
  let sorted := (names.qsort (fun a b => a.toString < b.toString)).toList.eraseDups.toArray

  let mut sigLines : Array String := #[]
  let mut axiomLines : Array String := #[]
  let mut spineLines : Array String := #[]
  let mut totalThms := 0
  let mut totalDefs := 0
  let mut badAxioms : Array String := #[]

  for n in sorted do
    let some ci := env.find? n | continue
    let k := kindOf ci
    if k == "ctor" || k == "recursor" then continue
    let fmtType ← ppExpr ci.type
    let tyStr := fmtType.pretty (width := 10000)
    let tyClean := String.intercalate " " ((tyStr.splitOn "\n").map trimStr |>.filter (· != ""))

    let modStr := match env.getModuleIdxFor? n with
      | some idx => env.header.moduleNames[idx.toNat]!.toString
      | none => "<local>"

    if k == "theorem" then
      totalThms := totalThms + 1
      let axioms ← Lean.collectAxioms n
      let axSorted := axioms.qsort (fun a b => a.toString < b.toString)
      let axList := axSorted.toList.map (·.toString)
      let axStr := if axList.isEmpty then "[]" else "[" ++ String.intercalate ", " axList ++ "]"
      axiomLines := axiomLines.push s!"{n} : {axStr}"
      for ax in axList do
        if ax != "propext" && ax != "Quot.sound" && ax != "Classical.choice" then
          badAxioms := badAxioms.push s!"{n} -> {ax}"
    else if k == "def" || k == "inductive" || k == "opaque" || k == "axiom" then
      totalDefs := totalDefs + 1

    if k == "axiom" then
      badAxioms := badAxioms.push s!"DECL_AXIOM {n}"

    sigLines := sigLines.push
      s!"  \{\"name\": \"{jsonEscape n.toString}\", \"kind\": \"{k}\", \"module\": \"{jsonEscape modStr}\", \"type\": \"{jsonEscape tyClean}\"}"

    let mut used : NameSet := {}
    used := ci.type.getUsedConstants.foldl (fun s c => s.insert c) used
    if let some v := ci.value? then
      used := v.getUsedConstants.foldl (fun s c => s.insert c) used
    let mut depUpigz : Array String := #[]
    let mut depZip : Array String := #[]
    let mut depMathlib : Array String := #[]
    for d in used.toList do
      if d == n || isPrivateName d then continue
      match env.getModuleIdxFor? d with
      | some idx =>
          let dm := env.header.moduleNames[idx.toNat]!
          if dm.getRoot == `Upigz then
            depUpigz := depUpigz.push d.toString
          else if dm.getRoot == `Zip then
            depZip := depZip.push d.toString
          else if isMathlibModule dm then
            depMathlib := depMathlib.push d.toString
      | none => pure ()
    depUpigz := (depUpigz.qsort (· < ·)).toList.eraseDups.toArray
    depZip := (depZip.qsort (· < ·)).toList.eraseDups.toArray
    depMathlib := (depMathlib.qsort (· < ·)).toList.eraseDups.toArray

    spineLines := spineLines.push
      s!"  \{\"name\": \"{jsonEscape n.toString}\", \"kind\": \"{k}\", \"module\": \"{jsonEscape modStr}\", \"upigz\": {jsonArrayStr depUpigz}, \"zip\": {jsonArrayStr depZip}, \"mathlib\": {jsonArrayStr depMathlib}}"

  IO.FS.createDirAll outDir
  IO.FS.writeFile (outDir / s!"{prefixName}_signatures.json")
    ("[\n" ++ String.intercalate ",\n" sigLines.toList ++ "\n]\n")
  IO.FS.writeFile (outDir / s!"{prefixName}_axioms.txt")
    (String.intercalate "\n" axiomLines.toList ++ "\n")
  IO.FS.writeFile (outDir / s!"{prefixName}_spine.json")
    ("[\n" ++ String.intercalate ",\n" spineLines.toList ++ "\n]\n")

  IO.println s!"AUDIT[{prefixName}] theorems={totalThms} def_ind_like={totalDefs} bad_axioms={badAxioms.size}"
  if !badAxioms.isEmpty then
    for b in badAxioms do
      IO.println s!"  BAD: {b}"

#eval (do
  let outDir : System.FilePath := match (← IO.getEnv "UPIGZ_AUDIT_OUT") with
    | some d => System.FilePath.mk d
    | none => System.FilePath.mk "research/lean_distillation"
  let pref : String := match (← IO.getEnv "UPIGZ_AUDIT_PREFIX") with
    | some p => p
    | none => "audit"
  runAudit outDir pref : MetaM Unit)

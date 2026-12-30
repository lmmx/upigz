import Zip
-- One member, one fresh output. The verified decoder's own bomb guard is raised, nothing else.
def main (args : List String) : IO UInt32 := do
  let some (path : String) := args[0]? | return 2
  let mode := args[1]?.getD "check"
  let input ← IO.FS.readBinFile path
  let start ← IO.monoNanosNow
  match Zip.Native.GzipDecode.decompress input (2 ^ 40) with
  | .error e => IO.eprintln s!"lean-zip: {e}"; return 1
  | .ok out =>
    let stop ← IO.monoNanosNow
    if mode == "time" then IO.eprintln s!"{out.size} {stop - start} 0"
    else
      let stdout ← IO.getStdout
      stdout.write out
      stdout.flush
    return 0

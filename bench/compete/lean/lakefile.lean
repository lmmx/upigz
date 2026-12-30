import Lake
open Lake DSL

package compete where
  moreLeancArgs := #["-O3", "-march=x86-64-v3"]

-- build.sh puts the pinned clone there
require «lean-zip» from "../lean-zip"

@[default_target] lean_exe «lean-zip-cat» where
  root := `Main

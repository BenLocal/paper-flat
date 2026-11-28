// Loads the image-processing wasm once; both pages wait on the same promise.
import init from '../pkg/paper_flat.js'

let wasm = null

export function ensureWasm() {
  // WXWebAssembly.instantiate takes a path inside the code package.
  wasm = wasm || init({ module_or_path: '/pkg/paper_flat_bg.wasm' })
  return wasm
}

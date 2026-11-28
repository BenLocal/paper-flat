// Hands the picked image from the home page to the scan page. Pixels can't go through the
// page URL, so the home page leaves a loader here and the scan page takes it on load.

let next = null

/** Leaves `load` (a function resolving to { data, width, height }) for the next scan page. */
export function give(load) {
  next = load
}

/** Takes the loader left by `give`, or null; each loader is taken once. */
export function take() {
  const load = next
  next = null
  return load
}

// Hands the picked image from the home page to the scan page. Pixels can't go through the
// page URL, so the home page leaves a loader here and the scan page takes it on load.

let next = null

/**
 * Leaves `load` (a function resolving to { data, width, height }) for the next scan page, with
 * the photo's file `path`, if any, to show while it is read.
 */
export function give(load, path) {
  next = { load, path }
}

/** Takes what `give` left, { load, path }, or null; each is taken once. */
export function take() {
  const taken = next
  next = null
  return taken
}

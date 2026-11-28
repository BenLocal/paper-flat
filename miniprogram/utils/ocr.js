// Text recognition with WeChat VisionKit (wx.createVKSession, OCR mode 2: images passed in),
// and redrawing the recognised lines as printed text in place.
//
// VisionKit runs on the phone and needs base library 2.27.0+. It does not run in DevTools.
// The anchor shape (text / subtext / box with four normalised points) follows the official
// demo miniprogram-demo/packageAPI/pages/ar/photo-ocr-detect.

// No event arrives when an image has no text, so stop waiting after this long. The request
// still counts as in flight afterwards: an answer that arrives later is passed to `onLate`.
const OCR_TIMEOUT = 30000
// VisionKit answers requests in the order they were sent, without saying which one an
// answer belongs to. So only one request is in flight at a time; a new one waits for the
// previous answer, or this long at most.
const IN_FLIGHT_LIMIT = 60000

let session = null
// The WebGL context handed to VisionKit, made once: a session per photo (see stopOcr) must not
// leave a new context behind each time, the phone runs out of them.
let gl
// The request VisionKit is working on: { started, resolve, reject, timer, timedOut, onLate,
// done (resolves once the answer arrives or the in-flight limit passes) }.
let current = null

export function ocrSupported() {
  return typeof wx.createVKSession === 'function' && (!wx.isVKSupport || wx.isVKSupport('v1'))
}

function startSession() {
  if (session) return session
  const mine = new Promise((resolve, reject) => {
    // The demo hands VisionKit a WebGL context; give it an offscreen one.
    if (gl === undefined) {
      try {
        gl = wx.createOffscreenCanvas({ type: 'webgl', width: 1, height: 1 }).getContext('webgl')
      } catch (e) {
        gl = null
      }
    }
    const s = wx.createVKSession({ track: { OCR: { mode: 2 } }, version: 'v1', gl: gl || undefined })
    const answer = (anchors, event) => {
      // An answer from a session stopped by stopOcr belongs to no request of the new one.
      if (session !== mine) return
      const req = current
      if (!req) {
        console.log(`VisionKit ${event} with no request`, anchors.length)
        return
      }
      current = null
      clearTimeout(req.timer)
      req.finish()
      const ms = Date.now() - req.started
      console.log(`VisionKit ${event}`, `${ms}ms`, anchors.length, req.timedOut ? '(late)' : '')
      if (!req.timedOut) req.resolve({ anchors, ms })
      else if (req.onLate) req.onLate({ anchors, ms })
    }
    // Which event carries the result is not documented for mode 2; the demo listens to
    // updateAnchors. addAnchors is taken as a result as well, in case new text comes that way.
    s.on('addAnchors', (anchors) => answer(anchors || [], 'addAnchors'))
    s.on('updateAnchors', (anchors) => answer(anchors || [], 'updateAnchors'))
    // Not an answer: it may come as VisionKit drops the previous text, seconds before the new
    // text (iPhone); taking it as "no text" lost those answers. Logged to see when it comes.
    s.on('removeAnchors', () => {
      const req = session === mine && current
      console.log('VisionKit removeAnchors', req ? `${Date.now() - req.started}ms` : '(no request)')
    })
    s.start((errno) => (errno ? reject(new Error(`VisionKit 启动失败 (${errno})`)) : resolve(s)))
  })
  session = mine
  mine.catch(() => {
    if (session === mine) session = null
  })
  return mine
}

/**
 * Ends the VisionKit session and drops the request in flight, so the next recognize starts
 * afresh: nothing of one photo (a request VisionKit never answered, its WebGL canvas) is left
 * for the next. Call when the page showing the photo goes away.
 */
export function stopOcr() {
  const req = current
  current = null
  if (req) {
    clearTimeout(req.timer)
    req.onLate = null
    if (!req.timedOut) req.resolve({ anchors: [], ms: 0, replaced: true })
    req.timedOut = true
    req.finish()
  }
  const old = session
  session = null
  if (!old) return
  old.then(
    (s) => {
      try {
        s.stop()
        s.destroy()
      } catch (e) {
        console.warn('VisionKit destroy', e)
      }
    },
    () => {},
  )
}

/**
 * Recognises text in RGBA `bytes`. Resolves with `{ lines, ms }`: lines `{ text, box }`, where
 * `box` is the four corners [tl, tr, br, bl] as [x, y] in pixels, or null when VisionKit gave
 * none; `ms` from sending the image to the answer. Rejects with `timeout: true` after
 * OCR_TIMEOUT; if the answer comes later, `onLate` gets it in the same shape.
 */
export async function recognize(bytes, width, height, onLate) {
  const s = await startSession()
  // A newer page replaces a recognition still in flight: drop the old caller, but let
  // VisionKit finish before sending more, or the answers get out of step.
  const previous = current
  if (previous) {
    previous.onLate = null
    if (!previous.timedOut) previous.resolve({ anchors: [], ms: 0, replaced: true })
    previous.timedOut = true
    await previous.done
  }
  const toResult = ({ anchors, ms, replaced }) => ({
    lines: anchors.map((a) => toLine(a, width, height)).filter((l) => l.text),
    ms,
    replaced: !!replaced,
  })
  const result = await new Promise((resolve, reject) => {
    let finish
    const done = new Promise((r) => (finish = r))
    const req = { started: Date.now(), resolve, timedOut: false, done, finish }
    req.onLate = onLate && ((answer) => onLate(toResult(answer)))
    req.timer = setTimeout(() => {
      req.timedOut = true
      reject(Object.assign(new Error(`VisionKit 在 ${OCR_TIMEOUT / 1000} 秒内没有返回结果`), { timeout: true }))
      // Give up on the answer altogether after the in-flight limit.
      setTimeout(() => {
        if (current === req) {
          current = null
          req.finish()
        }
      }, IN_FLIGHT_LIMIT - OCR_TIMEOUT)
    }, OCR_TIMEOUT)
    current = req
    // runOCR wants an ArrayBuffer of exactly width * height * 4 bytes.
    const frameBuffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength)
    s.runOCR({ frameBuffer, width, height })
  })
  return toResult(result)
}

function toLine(anchor, width, height) {
  const text = String(anchor.subtext || anchor.text || '').trim()
  const pts = Array.isArray(anchor.box) && anchor.box.length === 4 ? anchor.box : null
  if (!pts) return { text, box: null }
  // The demo treats the points as fractions of the image; accept pixels as well.
  const normalised = pts.every((p) => p.x <= 1.5 && p.y <= 1.5)
  const box = pts.map((p) => (normalised ? [p.x * width, p.y * height] : [p.x, p.y]))
  return { text, box }
}

/** RGB colour of the paper around a box: a bright percentile of pixels along its outline. */
function paperColor(bytes, width, height, box) {
  const samples = []
  for (let i = 0; i < 4; i++) {
    const [x0, y0] = box[i]
    const [x1, y1] = box[(i + 1) % 4]
    const steps = Math.max(2, Math.ceil(Math.hypot(x1 - x0, y1 - y0) / 4))
    for (let k = 0; k < steps; k++) {
      const x = Math.round(x0 + ((x1 - x0) * k) / steps)
      const y = Math.round(y0 + ((y1 - y0) * k) / steps)
      if (x < 0 || y < 0 || x >= width || y >= height) continue
      const o = (y * width + x) * 4
      samples.push([bytes[o], bytes[o + 1], bytes[o + 2]])
    }
  }
  if (!samples.length) return [255, 255, 255]
  samples.sort((a, b) => a[0] + a[1] + a[2] - (b[0] + b[1] + b[2]))
  return samples[Math.floor(samples.length * 0.75)]
}

/** Box grown by `by` times its height on every side, so ascenders and descenders are covered. */
function grow(box, by) {
  const [tl, tr, br, bl] = box
  const h = (Math.hypot(bl[0] - tl[0], bl[1] - tl[1]) + Math.hypot(br[0] - tr[0], br[1] - tr[1])) / 2
  const cx = (tl[0] + tr[0] + br[0] + bl[0]) / 4
  const cy = (tl[1] + tr[1] + br[1] + bl[1]) / 4
  return box.map(([x, y]) => {
    const d = Math.hypot(x - cx, y - cy) || 1
    return [x + ((x - cx) / d) * h * by, y + ((y - cy) / d) * h * by]
  })
}

/**
 * Paints over each recognised line on `ctx` (already holding `bytes`) with the paper colour
 * and writes the text in a printed font, rotated and sized to the original line.
 */
export function drawPrinted(ctx, bytes, width, height, lines) {
  for (const { text, box } of lines) {
    if (!box) continue
    const cover = grow(box, 0.15)
    const [r, g, b] = paperColor(bytes, width, height, cover)
    ctx.beginPath()
    cover.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)))
    ctx.closePath()
    ctx.fillStyle = `rgb(${r}, ${g}, ${b})`
    ctx.fill()

    const [tl, tr, br, bl] = box
    const w = (Math.hypot(tr[0] - tl[0], tr[1] - tl[1]) + Math.hypot(br[0] - bl[0], br[1] - bl[1])) / 2
    const h = (Math.hypot(bl[0] - tl[0], bl[1] - tl[1]) + Math.hypot(br[0] - tr[0], br[1] - tr[1])) / 2
    let size = h * 0.8
    ctx.font = `${size}px sans-serif`
    const measured = ctx.measureText(text).width
    if (measured > w) {
      size *= w / measured
      ctx.font = `${size}px sans-serif`
    }
    const dark = r * 0.299 + g * 0.587 + b * 0.114 < 110
    ctx.save()
    ctx.translate((tl[0] + bl[0]) / 2, (tl[1] + bl[1]) / 2)
    ctx.rotate(Math.atan2(tr[1] - tl[1], tr[0] - tl[0]))
    ctx.fillStyle = dark ? '#f5f5f5' : '#1a1a1a'
    ctx.textBaseline = 'middle'
    ctx.textAlign = 'left'
    ctx.fillText(text, 0, 0)
    ctx.restore()
  }
}

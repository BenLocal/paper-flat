// Text recognition with WeChat VisionKit (wx.createVKSession, OCR mode 2: images passed in),
// and redrawing the recognised lines as printed text in place.
//
// VisionKit runs on the phone and needs base library 2.27.0+. It does not run in DevTools.
// The anchor shape (text / subtext / box with four normalised points) follows the official
// demo miniprogram-demo/packageAPI/pages/ar/photo-ocr-detect.

// No event arrives when an image has no text, so give up waiting after this long. A dense
// page can take several seconds on a phone.
const OCR_TIMEOUT = 15000

let session = null
let pending = null

export function ocrSupported() {
  return typeof wx.createVKSession === 'function' && (!wx.isVKSupport || wx.isVKSupport('v1'))
}

function startSession() {
  if (session) return session
  session = new Promise((resolve, reject) => {
    // The demo hands VisionKit a WebGL context; give it an offscreen one.
    let gl
    try {
      gl = wx.createOffscreenCanvas({ type: 'webgl', width: 1, height: 1 }).getContext('webgl')
    } catch (e) {
      gl = undefined
    }
    const s = wx.createVKSession({ track: { OCR: { mode: 2 } }, version: 'v1', gl })
    s.on('updateAnchors', (anchors) => {
      if (!pending) return
      const { resolve: done, timer } = pending
      pending = null
      clearTimeout(timer)
      done(anchors || [])
    })
    s.start((errno) => (errno ? reject(new Error(`VisionKit 启动失败 (${errno})`)) : resolve(s)))
  })
  session.catch(() => {
    session = null
  })
  return session
}

/**
 * Recognises text in RGBA `bytes`. Resolves with lines `{ text, box }`, where `box` is the
 * four corners [tl, tr, br, bl] as [x, y] in pixels, or null when VisionKit gave none.
 */
export async function recognize(bytes, width, height) {
  const s = await startSession()
  // A newer page replaces a recognition still in flight; the caller drops the old result.
  if (pending) {
    clearTimeout(pending.timer)
    pending.resolve([])
    pending = null
  }
  const anchors = await new Promise((resolve, reject) => {
    const timeout = () => {
      pending = null
      reject(Object.assign(new Error(`VisionKit 在 ${OCR_TIMEOUT}ms 内没有返回结果`), { timeout: true }))
    }
    pending = { resolve, timer: setTimeout(timeout, OCR_TIMEOUT) }
    // runOCR wants an ArrayBuffer of exactly width * height * 4 bytes.
    const frameBuffer = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength)
    s.runOCR({ frameBuffer, width, height })
  })
  console.log('VisionKit anchors', anchors.length)
  return anchors.map((a) => toLine(a, width, height)).filter((l) => l.text)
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

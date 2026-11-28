import init, { detect_page, flatten as flattenPage, enhance, resize } from '../../pkg/paper_flat.js'
import {
  canvasToFile,
  fitSize,
  loadPixels,
  promisify,
  putPixels,
  queryCanvas,
  windowInfo,
} from '../../utils/image.js'
import { drawPrinted, ocrSupported, recognize } from '../../utils/ocr.js'

// Longest side of the working image. Bigger costs memory and time on the phone.
const MAX_SIDE = 1600
// Longest side of the copy used to find the page.
const DETECT_SIDE = 360
// Longest side of the copy used for text recognition: VisionKit gives no answer at all for a
// full-size page (about 2000 px).
const OCR_SIDE = 1280
// When the whole page times out, it is recognised in bands this tall (as a fraction of the
// width, close to a camera frame), each overlapping the next by a quarter.
const OCR_BAND = 0.75
// How close (CSS px) a touch must be to a corner to grab it.
const HANDLE_HIT = 40

const MODES = [
  { key: 'original', label: '原图', code: 0 },
  { key: 'gray', label: '灰度', code: 1 },
  { key: 'enhance', label: '增强', code: 2 },
  { key: 'bw', label: '黑白', code: 3 },
]

// Pixel buffers stay out of `data`: setData would copy them to the view layer.
const state = {
  src: null, // { data, width, height } photo, at most MAX_SIDE
  quad: null, // [tlx, tly, trx, try, brx, bry, blx, bly] in src pixels; may lie outside it
  bends: null, // per side (top, right, bottom, left) a, b of the edge's bend, see detect_page
  flat: null, // { data, width, height } flattened page
  view: null, // editor canvas
  result: null, // result canvas node
  px: null, // RGBA of the flattened page in the current mode
  lines: [], // recognised text lines { text, box }
  ocrRun: 0, // bumped per flatten, so a late OCR result for an older page is dropped
  drag: -1,
  frame: false,
  ms: {},
}

let wasm = null
function ensureWasm() {
  // WXWebAssembly.instantiate takes a path inside the code package.
  wasm = wasm || init({ module_or_path: '/pkg/paper_flat_bg.wasm' })
  return wasm
}

const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v))
const corners = (q) => [0, 1, 2, 3].map((i) => [q[2 * i], q[2 * i + 1]])
const dist = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1])
const fullQuad = ({ width: w, height: h }) => [0, 0, w - 1, 0, w - 1, h - 1, 0, h - 1]

/**
 * Points along side `i` of `quad` (already in canvas pixels), bent by `bends` as described at
 * detect_page: the edge lies `t (1 - t) (a + b t)` side lengths inside the straight side.
 */
function sidePoints(quad, bends, i, steps) {
  const [ax, ay] = quad[i]
  const [bx, by] = quad[(i + 1) % 4]
  const a = bends ? bends[2 * i] : 0
  const b = bends ? bends[2 * i + 1] : 0
  const pts = []
  for (let k = 0; k <= steps; k++) {
    const t = k / steps
    const off = t * (1 - t) * (a + b * t)
    // (-dy, dx) is the inward normal, as long as the side.
    pts.push([ax + (bx - ax) * t - (by - ay) * off, ay + (by - ay) * t + (bx - ax) * off])
  }
  return pts
}

/** Corner handles in canvas pixels, kept on the canvas when a corner lies outside the photo. */
function handles(pts, view) {
  const w = view.canvas.width / view.dpr
  const h = view.canvas.height / view.dpr
  return pts.map(([x, y]) => [clamp(x, 0, w), clamp(y, 0, h)])
}

function timed(key, fn) {
  const t0 = Date.now()
  const out = fn()
  state.ms[key] = Date.now() - t0
  return out
}

/** Display size that fits an image of `width` x `height` on screen. */
function viewSize(width, height) {
  const { windowWidth, windowHeight } = windowInfo()
  const scale = Math.min((windowWidth - 32) / width, (windowHeight * 0.6) / height)
  return { scale, viewW: Math.round(width * scale), viewH: Math.round(height * scale) }
}

Page({
  data: {
    stage: 'empty', // empty | edit | result
    ready: false,
    busy: false,
    status: '正在加载 wasm…',
    viewW: 0,
    viewH: 0,
    resultW: 0,
    resultH: 0,
    modeOptions: MODES.map((m) => ({ value: m.key, label: m.label })),
    mode: 'enhance',
    timings: '',
    quad: [],
    found: false,
    resultSize: '',
    ocr: 'idle', // idle | running | done | timeout | unsupported | error
    ocrText: '',
    ocrCount: 0,
    hasBoxes: false, // some line came with a position, so it can be redrawn in print
    printed: false,
    textVisible: false,
  },

  async onLoad() {
    try {
      await ensureWasm()
      this.setData({ ready: true, status: '拍一张文档照片，或者从相册选择' })
    } catch (e) {
      this.fail('wasm 加载失败', e)
    }
  },

  fail(what, e) {
    console.error(what, e)
    const reason = (e && (e.message || e.errMsg)) || String(e)
    this.setData({ busy: false, status: `${what}：${reason}` })
  },

  setDataAsync(data) {
    return new Promise((resolve) => this.setData(data, resolve))
  },

  onChoose() {
    wx.chooseMedia({
      count: 1,
      mediaType: ['image'],
      sourceType: ['camera', 'album'],
      sizeType: ['compressed'],
      success: (r) => this.openImage(() => loadPixels(r.tempFiles[0].tempFilePath, MAX_SIDE)),
      fail: (e) => {
        if (!/cancel/.test(e.errMsg)) this.fail('选择图片失败', e)
      },
    })
  },

  async openImage(load) {
    try {
      this.setData({ busy: true, status: '正在读取图片…' })
      await ensureWasm()
      const src = await load()
      state.src = src
      state.ms = {}

      const small = fitSize(src.width, src.height, DETECT_SIDE)
      const q = timed('detect', () => {
        const px = resize(src.data, src.width, src.height, small.width, small.height)
        return detect_page(px, small.width, small.height)
      })
      const found = q.length === 16
      const sx = src.width / small.width
      const sy = src.height / small.height
      // Corners of a page running out of the frame lie outside the photo; keep them there, so
      // the page keeps its shape. Bends are fractions of the side, so they need no scaling.
      state.quad = found
        ? Array.from(q.subarray(0, 8), (v, i) => (i % 2 === 0 ? v * sx : v * sy))
        : fullQuad(src)
      state.bends = found ? Array.from(q.subarray(8)) : null

      this.setData({ found, quad: state.quad.map(Math.round), timings: `找边 ${state.ms.detect}ms` })
      // Go straight to the flattened, enhanced page; 「调整」 there reopens the editor. Without
      // an edge the whole photo is used: a close-up of a book has no page outline in view, and
      // its text lines still get straightened.
      const flattened = await this.flatten()
      if (flattened && !found) {
        this.setData({ status: '没找到文档边缘，已按整张图处理；需要时点「调整」框选文档' })
      }
    } catch (e) {
      this.fail('打开图片失败', e)
    }
  },

  async showEditor() {
    const { src } = state
    const { scale, viewW, viewH } = viewSize(src.width, src.height)
    await this.setDataAsync({ stage: 'edit', viewW, viewH })
    const canvas = await queryCanvas(this, 'view')
    const dpr = windowInfo().pixelRatio
    const pw = Math.round(viewW * dpr)
    const ph = Math.round(viewH * dpr)
    canvas.width = pw
    canvas.height = ph
    const ctx = canvas.getContext('2d')
    // Scale the photo to the canvas once; redraws during a drag only put these pixels back.
    const img = putPixels(ctx, resize(src.data, src.width, src.height, pw, ph), pw, ph)
    state.view = { canvas, ctx, img, scale, dpr }
    this.drawEditor()
  },

  drawEditor() {
    const { ctx, img, scale, dpr } = state.view
    ctx.setTransform(1, 0, 0, 1, 0, 0)
    ctx.putImageData(img, 0, 0)
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)

    const pts = corners(state.quad).map(([x, y]) => [x * scale, y * scale])
    ctx.beginPath()
    ;[0, 1, 2, 3]
      .flatMap((i) => sidePoints(pts, state.bends, i, 24).slice(1))
      .forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)))
    ctx.closePath()
    ctx.fillStyle = 'rgba(0, 82, 217, 0.15)'
    ctx.fill()
    ctx.lineWidth = 2
    ctx.strokeStyle = '#0052d9'
    ctx.stroke()
    handles(pts, state.view).forEach(([x, y], i) => {
      ctx.beginPath()
      ctx.arc(x, y, i === state.drag ? 16 : 11, 0, Math.PI * 2)
      ctx.fillStyle = 'rgba(255, 255, 255, 0.9)'
      ctx.fill()
      ctx.stroke()
    })
    this.setData({ quad: state.quad.map(Math.round) })
  },

  // Redraw at most once per frame while dragging.
  requestDraw() {
    if (state.frame) return
    state.frame = true
    state.view.canvas.requestAnimationFrame(() => {
      state.frame = false
      this.drawEditor()
    })
  },

  onTouchStart(e) {
    const t = e.touches[0]
    const { scale } = state.view
    let best = -1
    let bestDist = HANDLE_HIT
    const pts = corners(state.quad).map(([x, y]) => [x * scale, y * scale])
    handles(pts, state.view).forEach(([x, y], i) => {
      const d = Math.hypot(x - t.x, y - t.y)
      if (d < bestDist) {
        bestDist = d
        best = i
      }
    })
    state.drag = best
    if (best >= 0) this.requestDraw()
  },

  onTouchMove(e) {
    if (state.drag < 0) return
    const t = e.touches[0]
    const { scale } = state.view
    const { width, height } = state.src
    state.quad[state.drag * 2] = clamp(t.x / scale, 0, width - 1)
    state.quad[state.drag * 2 + 1] = clamp(t.y / scale, 0, height - 1)
    // The two sides at this corner no longer follow the detected edge; straighten them.
    if (state.bends) {
      for (const side of [state.drag, (state.drag + 3) % 4]) {
        state.bends[2 * side] = 0
        state.bends[2 * side + 1] = 0
      }
    }
    this.requestDraw()
  },

  onTouchEnd() {
    if (state.drag < 0) return
    state.drag = -1
    this.requestDraw()
  },

  onResetQuad() {
    state.quad = fullQuad(state.src)
    state.bends = null
    this.drawEditor()
  },

  /** Sets the corners from the automated test. */
  setQuad(quad) {
    state.quad = quad.slice()
    state.bends = null
    this.drawEditor()
  },

  onFlatten() {
    this.flatten()
  },

  async flatten() {
    try {
      this.setData({ busy: true, status: '正在拉平…' })
      const { src, quad, bends } = state
      const [tl, tr, br, bl] = corners(quad)
      // Output keeps the page's proportions: the longer of each pair of opposite edges.
      const size = fitSize(
        Math.max(dist(tl, tr), dist(bl, br)),
        Math.max(dist(tl, bl), dist(tr, br)),
        MAX_SIDE,
      )
      // Perspective, bent edges and, from the text lines, waves inside the page, in one pass.
      const data = timed('warp', () =>
        flattenPage(
          src.data,
          src.width,
          src.height,
          Float32Array.from(quad),
          Float32Array.from(bends || []),
          size.width,
          size.height,
        ),
      )
      if (data.length === 0) throw new Error('四个角不能构成四边形，请重新调整')
      state.flat = { data, ...size }
      state.lines = []
      await this.setDataAsync({
        stage: 'result',
        resultSize: `${size.width}×${size.height}`,
        ocr: 'idle',
        ocrText: '',
        ocrCount: 0,
        hasBoxes: false,
        printed: false,
      })
      await this.renderResult()
      this.runOcr()
      return true
    } catch (e) {
      this.fail('拉平失败', e)
      return false
    }
  },

  /** Recognises the text of the current page in the background. */
  async runOcr() {
    const run = ++state.ocrRun
    if (!ocrSupported()) {
      this.setData({ ocr: 'unsupported' })
      return
    }
    try {
      this.setData({ ocr: 'running' })
      const lines = await this.recognizePage(run)
      if (!lines) return
      this.applyOcr(lines)
    } catch (e) {
      if (run !== state.ocrRun) return
      console.error('OCR', e)
      this.setData({ ocr: e && e.timeout ? 'timeout' : 'error' })
    }
  },

  /** Takes recognised lines `{ text, box }`; the automated test calls this with fixed lines. */
  /**
   * Recognises the current page: a copy at most OCR_SIDE pixels long, or band by band if that
   * times out. Lines are in the page's own pixels. Resolves null once a newer page took over.
   */
  async recognizePage(run) {
    const { px, flat } = state
    const size = fitSize(flat.width, flat.height, OCR_SIDE)
    const { width: w, height: h } = size
    const scale = flat.width / w
    const img = scale > 1 ? resize(px, flat.width, flat.height, w, h) : px
    const attempt = async (data, height, label) => {
      const t0 = Date.now()
      try {
        const lines = await recognize(data, w, height)
        console.log('OCR', label, `${w}x${height}`, `${Date.now() - t0}ms`, `${lines.length} lines`)
        return lines
      } catch (e) {
        console.log('OCR', label, `${w}x${height}`, `${Date.now() - t0}ms`, e.message)
        throw e
      }
    }
    const toPage = (lines, dy) =>
      lines.map((l) => ({
        ...l,
        box: l.box && l.box.map(([x, y]) => [x * scale, (y + dy) * scale]),
      }))

    const t0 = Date.now()
    try {
      const lines = await attempt(img, h, 'page')
      if (run !== state.ocrRun) return null
      state.ms.ocr = Date.now() - t0
      return toPage(lines, 0)
    } catch (e) {
      if (!e.timeout || run !== state.ocrRun) throw e
    }

    // Rows are contiguous in RGBA, so a band is a slice. Each band keeps the lines whose
    // centre falls in its share of the overlaps, so no line is counted twice.
    const band = Math.min(h, Math.round(w * OCR_BAND))
    const overlap = Math.round(band / 4)
    const lines = []
    let answered = false
    for (let top = 0; ; top += band - overlap) {
      const bottom = Math.min(h, top + band)
      let got = []
      try {
        got = await attempt(img.subarray(top * w * 4, bottom * w * 4), bottom - top, `band ${top}`)
        answered = true
      } catch (e) {
        if (!e.timeout) throw e
      }
      if (run !== state.ocrRun) return null
      const from = top === 0 ? -Infinity : top + overlap / 2
      const to = bottom === h ? Infinity : bottom - overlap / 2
      for (const l of toPage(got, top)) {
        // Lines without a box can only be told apart by their text.
        const keep = l.box
          ? ((cy) => cy >= from && cy < to)(l.box.reduce((sum, p) => sum + p[1], 0) / 4 / scale)
          : !lines.some((o) => !o.box && o.text === l.text)
        if (keep) lines.push(l)
      }
      if (bottom === h) break
    }
    if (!answered) {
      throw Object.assign(new Error('VisionKit 没有返回结果'), { timeout: true })
    }
    state.ms.ocr = Date.now() - t0
    return lines
  },

  applyOcr(lines) {
    state.lines = lines
    this.setData({
      ocr: 'done',
      ocrText: lines.map((l) => l.text).join('\n'),
      ocrCount: lines.length,
      hasBoxes: lines.some((l) => l.box),
    })
    if (this.data.printed) this.drawResult()
  },

  async renderResult() {
    const { flat } = state
    const mode = MODES.find((m) => m.key === this.data.mode)
    const px = timed('enhance', () => enhance(flat.data, flat.width, flat.height, mode.code))
    const { scale, viewW, viewH } = viewSize(flat.width, flat.height)
    await this.setDataAsync({ resultW: viewW, resultH: viewH })
    // Full-resolution pixels on the canvas, scaled down by CSS, so saving keeps every pixel.
    const canvas = await queryCanvas(this, 'result')
    canvas.width = flat.width
    canvas.height = flat.height
    state.result = canvas
    state.px = px
    this.drawResult()
    const { detect, warp: w, enhance: en } = state.ms
    this.setData({
      busy: false,
      status: scale < 1 ? '点图片可放大查看，保存时导出原尺寸' : '点图片可放大查看',
      timings: `找边 ${detect}ms · 拉平 ${w}ms · ${mode.label} ${en}ms`,
    })
  },

  /** Puts the current pixels on the result canvas, with printed text over them if switched on. */
  drawResult() {
    const { result, px, flat, lines } = state
    const ctx = result.getContext('2d')
    putPixels(ctx, px, flat.width, flat.height)
    if (this.data.printed) drawPrinted(ctx, px, flat.width, flat.height, lines)
  },

  onPrintedChange(e) {
    this.setData({ printed: e.detail.value }, () => this.drawResult())
  },

  onShowText() {
    this.setData({ textVisible: true })
  },

  onTextVisible(e) {
    this.setData({ textVisible: e.detail.visible })
  },

  onCopyText() {
    wx.setClipboardData({ data: this.data.ocrText })
  },

  onModeChange(e) {
    this.changeMode(e.detail.value)
  },

  async changeMode(mode) {
    if (mode === this.data.mode || this.data.busy) return
    try {
      await this.setDataAsync({ mode, busy: true })
      await this.renderResult()
    } catch (err) {
      this.fail('处理失败', err)
    }
  },

  /** Writes the result canvas to a temporary JPEG and returns its path. */
  exportFile() {
    return canvasToFile(state.result)
  },

  onSave() {
    this.save()
  },

  async save() {
    try {
      const filePath = await this.exportFile()
      await promisify(wx.saveImageToPhotosAlbum, { filePath })
      wx.showToast({ title: '已保存到相册' })
    } catch (e) {
      const msg = (e && e.errMsg) || ''
      if (/auth|deny/.test(msg)) {
        wx.showModal({
          title: '需要相册权限',
          content: '保存图片需要允许访问相册，可以在设置里打开',
          confirmText: '去设置',
          success: (r) => r.confirm && wx.openSetting(),
        })
      } else if (!/cancel/.test(msg)) {
        this.fail('保存失败', e)
      }
    }
  },

  onPreview() {
    this.preview()
  },

  async preview() {
    try {
      const path = await this.exportFile()
      wx.previewImage({ urls: [path] })
    } catch (e) {
      this.fail('预览失败', e)
    }
  },

  onBackToEdit() {
    this.backToEdit()
  },

  async backToEdit() {
    try {
      await this.showEditor()
      this.setData({ status: '拖动四个角调整，然后再点「拉平」' })
    } catch (e) {
      this.fail('返回编辑失败', e)
    }
  },

  onRestart() {
    Object.assign(state, {
      src: null,
      quad: null,
      bends: null,
      flat: null,
      view: null,
      result: null,
      px: null,
      lines: [],
    })
    state.ocrRun++
    this.setData({
      stage: 'empty',
      ocr: 'idle',
      ocrText: '',
      ocrCount: 0,
      hasBoxes: false,
      printed: false,
      textVisible: false,
      status: '拍一张文档照片，或者从相册选择',
      timings: '',
      quad: [],
    })
  },
})

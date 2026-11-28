// Getting pixels in and out of the mini program. All processing happens in wasm.

export function windowInfo() {
  return wx.getWindowInfo ? wx.getWindowInfo() : wx.getSystemInfoSync()
}

/** Size scaled down (never up) so that the longer side is at most `max`. */
// Longest side of the working image. Bigger costs memory and time on the phone (iPhone runs
// the wasm 10-20x slower than DevTools).
export const MAX_SIDE = 1600

export function fitSize(width, height, max) {
  const scale = Math.min(1, max / Math.max(width, height))
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  }
}

function promisify(fn, options = {}) {
  return new Promise((resolve, reject) => fn({ ...options, success: resolve, fail: reject }))
}

/** Decodes an image file into RGBA pixels, scaled so the longer side is at most `maxSide`. */
export async function loadPixels(path, maxSide) {
  const info = await promisify(wx.getImageInfo, { src: path })
  const { width, height } = fitSize(info.width, info.height, maxSide)
  const canvas = wx.createOffscreenCanvas({ type: '2d', width, height })
  const ctx = canvas.getContext('2d')
  const img = canvas.createImage()
  await new Promise((resolve, reject) => {
    img.onload = resolve
    img.onerror = () => reject(new Error(`无法读取图片：${path}`))
    img.src = path
  })
  ctx.drawImage(img, 0, 0, width, height)
  const { data } = ctx.getImageData(0, 0, width, height)
  return { data, width, height }
}

/** Resolves with the node of `<canvas type="2d" id="...">` on the page. */
export function queryCanvas(page, id) {
  return new Promise((resolve, reject) => {
    page
      .createSelectorQuery()
      .select(`#${id}`)
      .fields({ node: true, size: true })
      .exec((res) => {
        const node = res && res[0] && res[0].node
        node ? resolve(node) : reject(new Error(`找不到画布 #${id}`))
      })
  })
}

/** Copies RGBA bytes onto a canvas 2d context at (0, 0). */
export function putPixels(ctx, bytes, width, height) {
  const img = ctx.createImageData(width, height)
  img.data.set(bytes)
  ctx.putImageData(img, 0, 0)
  return img
}

export function canvasToFile(canvas) {
  return promisify(wx.canvasToTempFilePath, { canvas, fileType: 'jpg', quality: 0.92 }).then(
    (r) => r.tempFilePath,
  )
}

export { promisify }

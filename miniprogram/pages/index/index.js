import { ensureWasm } from '../../utils/wasm.js'
import { give } from '../../utils/handoff.js'
import { MAX_SIDE, loadPixels } from '../../utils/image.js'
import Toast from 'tdesign-miniprogram/toast/index'

Page({
  data: {
    ready: false,
    status: '正在加载 wasm…', // read by the tests
  },

  async onLoad() {
    try {
      // Load the wasm while the user picks a photo.
      await ensureWasm()
      this.setData({ ready: true, status: '拍一张文档照片，或者从相册选择' })
    } catch (e) {
      this.fail('wasm 加载失败', e)
    }
  },

  fail(what, e) {
    console.error(what, e)
    const reason = (e && (e.message || e.errMsg)) || String(e)
    const status = `${what}：${reason}`
    this.setData({ status })
    Toast({ context: this, selector: '#t-toast', message: status, theme: 'error', duration: 3500 })
  },

  onChoose() {
    wx.chooseMedia({
      count: 1,
      mediaType: ['image'],
      sourceType: ['camera', 'album'],
      sizeType: ['compressed'],
      success: (r) => {
        const path = r.tempFiles[0].tempFilePath
        this.open(() => loadPixels(path, MAX_SIDE), path)
      },
      fail: (e) => {
        if (!/cancel/.test(e.errMsg)) this.fail('选择图片失败', e)
      },
    })
  },

  /** Opens the scan page on the image `load` resolves to (from file `path`); back returns here. */
  open(load, path) {
    give(load, path)
    wx.navigateTo({ url: '/pages/scan/scan', fail: (e) => this.fail('打开页面失败', e) })
  },
})

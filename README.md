# paper-flat（文档扫描）

本地文档扫描微信小程序：拍一张文档照片，自动找边、拉平（透视矫正）、增强、识别文字，然后保存到相册。识别出的文字可以复制，也可以在原位置换成印刷体。

图像处理全部用 Rust 写，基于 [opencv-no-c](https://github.com/eugenehp/opencv-no-c)（纯 Rust 移植的 OpenCV core / imgproc），编译成 WebAssembly，在手机上运行。图片不上传，也不需要服务器。

- `crate/`：Rust 图像处理，用 [wx-wasm-bindgen](https://github.com/BenLocal/wx-wasm-bindgen) 生成小程序能用的绑定
- `miniprogram/`：小程序工程
- `test/`：用 miniprogram-automator 在微信开发者工具里跑完整流程

## 构建

```bash
rustup target add wasm32-unknown-unknown
brew install binaryen
cargo install --git https://github.com/BenLocal/wx-wasm-bindgen
./build.sh
```

生成的 wasm 和 JS 绑定输出到 `miniprogram/pkg/`（没有提交到仓库）。iOS 上的 `WXWebAssembly` 只支持 WebAssembly MVP，所以 `build.sh` 用 `-C target-cpu=mvp` 编译，预编译的 `std` 里还剩下的新指令由 wx-wasm-bindgen 调用 binaryen 的 `wasm-opt` 降级（见 wx-wasm-bindgen 的 [docs/ios.md](https://github.com/BenLocal/wx-wasm-bindgen/blob/main/docs/ios.md)）。`crate/Cargo.toml` 里的 `wasm-bindgen` 版本必须和 wx-wasm-bindgen 使用的版本一致（当前是 `=0.2.130`）。

Rust 单元测试在主机上跑：

```bash
cd crate && cargo test
```

## 在开发者工具中运行

1. 执行 `./build.sh`，再在 `miniprogram/` 里执行 `npm install`。界面用的是 [TDesign](https://tdesign.tencent.com/miniprogram/overview)，`postinstall` 会把它复制到 `miniprogram_npm/`，不用再在开发者工具里点「构建 npm」
2. 用微信开发者工具导入 `miniprogram/`。`project.config.json` 里的 AppID 是 `touristappid`，现在的开发者工具已经不认这个 ID 了，导入时请选择自己的 AppID 或测试号

`project.config.json` 打开了「过滤无依赖文件」，`app.json` 打开了组件按需注入（`lazyCodeLoading`）。TDesign 完整有 5MB 多，这样上传时只带用到的组件，主包才能控制在 2MB 以内。`.wasm` 也会被当成无依赖文件，所以用 `packOptions.include` 把 `pkg/` 加了回来。

开发者工具打开工程时，可能会把你选的 AppID 写回 `project.config.json`。提交前要改回 `touristappid`，自己的 AppID 只放在 `project.private.config.json` 里。

## 自动化测试

```bash
cd test && npm install
npm run devtools
```

需要先登录开发者工具，并在 设置 → 安全设置 里打开「服务端口」。如果 CLI 不在 `/Applications/wechatwebdevtools.app/Contents/MacOS/cli`，用 `WECHAT_DEVTOOLS_CLI` 指定。

脚本会用 `touristappid` 打开工程。开发者工具报「不存在此 AppID」时，在 `miniprogram/project.private.config.json`（已被 git 忽略）里写上自己的 AppID：

```json
{
  "appid": "wx..."
}
```

测试会在小程序里画一张示例图（`test/sample.mjs`）并打开它，检查找到的四个角和示例图的真实四个角接近、页面直接进入结果页，然后切换四种模式，用固定的文字行检查印刷体重绘，最后导出 JPEG。VisionKit 在开发者工具里不可用，文字识别本身要在真机上验证。

## 处理流程

| 步骤 | 位置 | 做法 |
| --- | --- | --- |
| 读图 | JS | `wx.chooseMedia` 选图，画到离屏 canvas 上读出 RGBA，长边限制在 1600 像素（iPhone 上 wasm 比开发者工具慢 10～20 倍，像素少一些处理快一些） |
| 找边 | wasm `detect_page` | 缩到 360 像素。先找边线：亮度（取对数，阴影里的边也能找到）和两个色差通道（YCrCb 的 Cr、Cb，颜色不同、亮度相近的纸和桌面也能分开）各做一次闭运算去掉文字、`GaussianBlur`、`Canny`，合在一起。再提三个候选区域：边线图里最大的一块；最大的亮色连通区域（灰度 Otsu）；画面中心颜色相近的连通区域。每个候选取外轮廓（`findContours`），先用凸包上围出最大面积的四个顶点粗定四条边，再沿每条边用 `fitLine` 拟合直线（逐步收窄，只留离边越来越近的点），相邻直线的交点就是四个角，所以文档超出画面时角会落在画面外。每条边沿线落在边线上的比例最低的那条决定候选的得分，取得分最高的。最后给每条边拟合一条弯曲度（三次曲线），沿弯曲的边比沿直线更贴合边线时才保留；纸明显弯曲时，还会把直线和弯曲一起拟合来重新定角 |
| 调整 | JS | 首页选图后进入扫描页（`pages/scan`），返回键和返回手势回到首页；提示信息用 toast 浮在页面底部，不挤占按钮。找到边缘时直接拉平，没找到时按整张图拉平；在结果页点「调整」时，在 canvas 上拖动四个角。弯曲的边按曲线画出来；拖动某个角后，和它相连的两条边改成直线 |
| 拉平 | wasm `warp` | 用 `getPerspectiveTransform` 由四个角解出透视矩阵，逐像素反向映射加双线性插值，输出尺寸取对边长度的较大值。边是弯的时候，再按 Coons 曲面的方式把四条边的弯曲量插值到整页，弯曲的边被拉成直边。采样循环是自己写的：opencv-no-c 的 `warpPerspective` 是逐像素逐通道的参考实现，慢十倍左右 |
| 增强 | wasm `enhance` | 估计每个位置的纸面亮度（`resize` 缩小、`dilate` 膨胀去掉文字、`blur` 模糊，再放大回原尺寸），用它去除阴影和光照不均。「增强」按 RGB 三个通道分别估计，纸的颜色也一起除掉，纸变成白色：白纸或略带颜色的纸保留墨迹颜色；明显的彩色纸（如绿卡纸）输出灰度，并把对比度拉得更陡。「黑白」做阈值化 |
| 拉直 | wasm `flatten` | 和拉平一起做：先拉平一张长边 600 像素的小图，在上面量文字行，再把纠正量并进拉平，整张图只挪一次像素。按文字行去掉纸面中间的波浪和折痕：把页面竖着切成 24 条，每条按行统计有多黑，得到一条每行字一个峰的曲线；相邻两条的曲线做互相关，错开多少就说明那里的文字行斜了多少。斜率填进网格、平滑掉缺口和错误值，沿每一行累加就知道每个点比页面中线高或低多少，再按这个上下挪像素。一遍纠正不完，所以做两遍。文字太少（照片、插图）时不处理；彩色笔画不参与测量 |
| 识别 | JS `utils/ocr.js` | VisionKit（`wx.createVKSession`，OCR mode 2）在手机本地识别拉平后的图片，每行返回文字和四个角点。整页原图太大时 VisionKit 不返回结果，所以先缩到长边 1280 像素，角点再换算回原图。VisionKit 按发送顺序返回结果、不标明对应哪次请求，所以同一时间只发一个请求，最多等 30 秒，超时后晚到的结果仍会显示；结果页会显示识别用的图片尺寸和耗时 |
| 印刷体 | JS `utils/ocr.js` | 用每行外圈的纸面颜色盖住原文字，再按原来的角度和高度写上印刷体 |
| 导出 | JS | 原尺寸像素画到结果 canvas 上，`wx.canvasToTempFilePath` 导出后保存到相册 |

wasm 的大小大约 280 KB（自己实现算法时约 52 KB）。在开发者工具里，处理 1200×1600 的示例图耗时为：找边约 210ms，拉平（含拉直）约 140ms，增强约 60ms。找边比最初的版本（约 20ms）慢很多，换来的是阴影、彩色背景下也能找准。真机上的耗时还需要实测。

`images/` 里的照片是找边的回归样例，`cargo test` 会检查它们的四个角。

## 已知限制

- 白纸放在白桌面上、四条边都看不清时会找不准，这时需要手动拖动四个角。
- 文档超出画面时，画面外的那部分拉平后是边缘像素拉伸出来的，不是真实内容。
- 页面中间的波浪和折痕靠文字行来拉直，只纠正上下方向；没有文字的地方跟着附近的文字行走，纯图片页面不处理。
- 文档和背景之间对比度太低时，会提示没找到文档边缘，四个角默认放在整张图的四角。
- 还没有处理照片的 EXIF 方向信息，也还没有在 iOS 和 Android 真机上验证过。
- 导出 PDF、多页扫描都还没做。
- VisionKit OCR 需要基础库 2.27.0 以上，只能在真机上运行；对手写字的识别效果还没验证过。
- TDesign 的图标字体从 `tdesign.gtimg.com` 加载，没有网络时图标不显示。

## 上线前要准备的

- **小程序备案**：2023 年 9 月以后，所有小程序都要先完成备案才能上架，个人主体也一样。不用服务器只能省掉域名备案，小程序本身的备案省不掉。
- **用户隐私保护指引**：用到了 `chooseMedia`（相机、相册）和 `saveImageToPhotosAlbum`（写入相册），要在后台的「用户隐私保护指引」里声明这些用途。
- **类目**：选「工具」类下的相关类目。不做分享、不做社区，更容易通过审核。
- **云端 OCR**：如果 VisionKit 认不出手写字，再考虑云端 OCR。到时需要自己的服务器和备案过的域名，或者使用云开发，而且图片要上传。

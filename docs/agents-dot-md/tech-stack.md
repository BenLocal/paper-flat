# 技术栈与实现规范

> 技术选型、构建与验证命令；写代码前先看本文，按既有方式扩展。

结构与取舍见 `architecture.md`。

## 一、项目概览

- 定位：本地文档扫描微信小程序（「文档扫描」）：拍照 → 找边 → 拉平 → 拉直 → 增强 → 识别文字 → 保存。图片不上传，没有服务器。
- 仓库形态：Rust crate（编译成 wasm）+ 原生小程序 + e2e 测试脚本同仓。

## 二、核心技术栈

| 类别 | 选型 | 版本 | 备注 |
|---|---|---|---|
| 图像处理 | Rust + opencv-no-c-core / opencv-no-c-imgproc | 0.1.0 | 纯 Rust 的 OpenCV 移植，依赖名 `cv-core` / `cv-imgproc` |
| wasm 绑定 | wasm-bindgen + wx-wasm-bindgen | `=0.2.130` | 两者版本必须一致 |
| wasm 降级 | binaryen `wasm-opt` | brew | 由 wx-wasm-bindgen 调用，降到 MVP |
| 小程序 UI | 原生小程序 + TDesign | 见 `miniprogram/package.json` | 组件按需注入 |
| 文字识别 | VisionKit（`wx.createVKSession` OCR mode 2） | 基础库 2.27.0+ | 只在真机上可用 |
| 测试 | `cargo test`；miniprogram-automator | ^0.12.1 | 照片回归样例在 `images/` |

## 三、构建与验证命令

```bash
# wasm + 绑定（输出 miniprogram/pkg/，不入库）
./build.sh

# Rust 单元测试（含 images/ 下照片的四角回归）与静态检查
cd crate && cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test

# 开发者工具里跑完整流程（需先 ./build.sh、登录开发者工具、开服务端口）
cd test && npm install && npm run devtools
```

## 四、其他约定

- 提交规范：conventional commits，英文，带 body 和 `Signed-off-by:`；不写 AI 的 `Co-Authored-By`。
- wasm 导出函数在 `crate/src/lib.rs`，失败时返回空数组，JS 侧用长度判断。
- 坐标与图像都是 RGBA 字节 + 宽高；四个角顺序 `[tl, tr, br, bl]`。

## 五、新增一个图像处理步骤要动哪些文件

参照 `straighten`：

1. `crate/src/<step>.rs` — 实现，返回 `cv_core::Result`。
2. `crate/src/lib.rs` — `mod` 声明 + `#[wasm_bindgen]` 导出，校验输入。
3. `crate/src/tests.rs` — 合成图测试行为。
4. `miniprogram/pages/index/index.js` — 导入并调用，用 `timed()` 计时。
5. `README.md` —《处理流程》表格加一行。
6. 验证：`cargo test`、`./build.sh`、`npm run devtools`。

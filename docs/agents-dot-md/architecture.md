# 系统架构

> 处理流水线、wasm 与小程序的边界、关键设计取舍；动结构或加步骤前先看本文。

技术选型和命令见 `tech-stack.md`。

## 一、整体结构

```
小程序 pages/scan (JS) ──调用──> pkg/paper_flat.js (wx-wasm-bindgen 绑定) ──> paper_flat_bg.wasm (crate/)
        │                                                                  ├─ detect.rs     找边
        │                                                                  ├─ geometry.rs   拉平
        │                                                                  ├─ straighten.rs 拉直
        │                                                                  ├─ enhance.rs    增强
        │                                                                  └─ image.rs      Mat 转换与共用调用
        └──> utils/ocr.js (VisionKit) / utils/image.js (canvas 读写像素、导出)
```

全部在手机本地运行。两个页面：`pages/index` 首页选图，`navigateTo` 打开 `pages/scan` 做调整和结果，返回键、返回手势都回到首页。图片像素不能走页面 URL，首页把加载函数放进 `utils/handoff.js`，扫描页 `onLoad` 取走。

## 二、模块与依赖方向

| 模块 | 职责 | 禁止 |
|---|---|---|
| `crate/src/lib.rs` | wasm 导出，只做输入校验和格式转换 | 写算法 |
| `crate/src/*.rs` | 算法；共用的 OpenCV 调用放 `image.rs` | 依赖 wasm-bindgen 类型 |
| `miniprogram/pages/index` | 首页：选图，预加载 wasm | 处理图片 |
| `miniprogram/pages/scan` | 调整与结果：流程编排、计时、提示（toast） | 做逐像素计算（放 wasm） |
| `miniprogram/utils` | canvas 像素读写、OCR 封装 | 依赖页面状态 |

## 三、关键链路：拍照到结果

1. 首页选图后打开扫描页；`scan.js` 读图到 RGBA（长边 ≤1600），缩到 360 调 `detect_page` → 16 个数（4 角 + 4 边弯曲）。
2. 找到就 `warp`（透视 + Coons 弯曲校正）→ `straighten`（按文字行去波浪）。没找到进入拖角编辑。
3. `enhance` 按模式出图，画到 canvas；后台跑 VisionKit OCR，可把文字重绘成印刷体。

## 四、关键设计决策

- **找边用边线 + 拟合直线求交点**：区域法在阴影、地垫和纸一样亮时会框错；直线求交让超出画面的角也能算出来。重新评估信号：出现边线检测稳定失败的新样例。
- **拉直用相邻竖条的行亮度曲线互相关**：按连通域找文字行会被涂鸦连成一片；互相关对涂鸦不敏感。只纠正上下方向。
- **热路径不用 opencv-no-c 的慢函数**：见 `code-checklist.md` 第 5 条。
- **照片回归样例**：`images/*.jpg` 在 `cargo test` 里检查四角，改找边必须保持通过；需要改期望值时说明原因。

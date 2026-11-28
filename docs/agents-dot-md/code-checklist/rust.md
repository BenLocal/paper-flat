# 代码 checklist：Rust 专项

> 改 Rust 代码时必须逐条对照的语言专项；通用条目见上级的 `code-checklist.md`。

---

# Rust 专项

## R1. 可恢复错误用 Result，并保留错误来源

库代码把可恢复失败返回为 `Result`，使用 `?` 传播；补上下文时保留 source，便于沿错误链定位。`unwrap` / `expect` 只用于测试或已经由不变量证明不可能失败的分支，并写清该不变量。

- 反例：对文件、网络响应或用户输入直接 `.unwrap()`。
- 正例：沿用项目既有错误类型，例如 `map_err(|source| ConfigError::Read { path: path.to_owned(), source })?`；项目已经使用 `anyhow` 时才用 `with_context(...)`。

## R2. clone 必须表达所有权需要，避免为绕过借用检查器复制

先调整借用范围、参数类型或数据结构，再考虑 `clone`。大对象、集合和热路径上的 clone 要说明所有权为何必须独立；共享只读数据优先借用，跨线程共享再按需要使用 `Arc`。

- 反例：为消除一次借用错误，把整个 `Vec<Record>` 在循环中反复 clone。
- 正例：函数接收 `&[Record]`，或缩短可变借用范围后再访问其他字段。

## R3. unsafe 块要小，并写明 SAFETY 不变量

把 `unsafe` 收敛在最小边界，紧邻写 `// SAFETY:` 说明调用者保证、生命周期、对齐、别名和线程安全条件；对外暴露安全封装。新增 unsafe 后补覆盖边界条件的测试，能用安全 API 实现时优先使用安全 API。

- 反例：用一个大 `unsafe` 块包住整段业务逻辑，没有说明前置条件。
- 正例：只把必须的指针解引用放进小块，并在上一行写清调用点如何满足 SAFETY 不变量。

## R4. async 任务中不执行阻塞操作，不跨 await 持锁

文件重 I/O、阻塞系统调用和 CPU 重任务放到专用线程或 `spawn_blocking`；释放 mutex guard 后再 `.await`，避免阻塞执行器或形成死锁。启动的任务要有取消、超时和 join/回收路径。

- 反例：在 Tokio task 里直接跑重 CPU 工作，或持有 `MutexGuard` 时调用异步网络请求。
- 正例：阻塞工作交给 `spawn_blocking`；在 `.await` 前用小作用域释放 guard。

## R5. 并发边界明确 Send / Sync 与锁范围

共享可变状态用适合的同步原语保护，把临界区压到最小；不要为绕过编译错误随意添加 `unsafe impl Send/Sync`。处理 poisoned lock 或 channel 关闭时保留业务上下文，不用无条件 unwrap。

- 反例：给含非线程安全指针的类型直接写 `unsafe impl Send` 来通过编译。
- 正例：重新设计所有权边界；确需共享时使用满足约束的 `Arc` 与同步原语，并保持锁区最小。

## R6. 索引、转换和算术在边界处显式校验

外部输入转整数使用 `TryFrom` / `try_into`，可能溢出的运算使用 `checked_*` / `saturating_*` 并选择符合业务的语义；不可信索引用 `.get()`，避免直接 `[]` 导致 panic。

- 反例：把外部 `i64` 直接 `as usize`，随后用 `items[index]` 访问。
- 正例：`let index = usize::try_from(raw_index)?; let item = items.get(index).ok_or(...)?;`。

## R7. 提交前格式化、静态检查并运行测试

改动必须通过 `cargo fmt --check`、`cargo check` 和项目测试；按项目约定运行 `cargo clippy --all-targets --all-features -- -D warnings`。涉及 feature、target 或 unsafe 的代码要覆盖对应组合，不能只验证默认 feature。

- 反例：只跑默认 feature 的 `cargo check`，却修改了可选 feature 或跨平台模块。
- 正例：按 CI 的 feature / target 组合执行 fmt、clippy、test，并记录本机无法验证的交叉编译边界。

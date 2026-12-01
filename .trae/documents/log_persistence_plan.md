# 日志持久化 + 单条删除 实现方案

## 背景 / 调研结论

当前「生成队列」的 TASK LOG 数据来自 `H3App.ws_log`（[app.rs:364](file:///home/acproject/workspace/rust_projects/comfyui-rust/crates/h3-studio/src/app.rs#L364)）：

- 类型 `VecDeque<(std::time::Instant, String)>`，纯内存环形缓冲，硬上限 **300 条**（[app.rs:1049-1051](file:///home/acproject/workspace/rust_projects/comfyui-rust/crates/h3-studio/src/app.rs#L1049-L1051)）。**应用重启即丢失**，且老作业的日志会被新日志挤出。
- `Instant` 不可 serde 序列化，无法直接落盘。
- 条目是 `(时间, 字符串)` 元组，**没有稳定 id**，无法安全地按位置删除（过滤后索引会错位）。
- 每条作业日志带 `[short_id]` 前缀（prompt_id 前 8 字符）用于作业关联；Python traceback 作为**一整条**含 `\n` 的字符串存入（[ws.rs:121-124](file:///home/acproject/workspace/rust_projects/comfyui-rust/crates/h3-studio/src/ws.rs#L121-L124)）。

现有持久化基础设施：`AppLocalState` → `~/.h3-studio/state.json`，`load()`/`save()` 同步写盘（[state.rs:130-156](file:///home/acproject/workspace/rust_projects/comfyui-rust/crates/h3-studio/src/state.rs#L130-L156)）。`maybe_poll` 每 1.5s 跑一次（[app.rs:1197-1224](file:///home/acproject/workspace/rust_projects/comfyui-rust/crates/h3-studio/src/app.rs#L1197-L1224)），是挂接「延迟落盘」的理想位置。

渲染端在 [queue.rs](file:///home/acproject/workspace/rust_projects/comfyui-rust/crates/h3-studio/src/screens/queue.rs)：垂直 `ScrollArea` + 可选中 `Label`，`stick_to_bottom`，按 `app.ui.log_filter`（short_id）过滤。

## 已确认的用户决策

1. **保留策略**：全局总条数上限 **5000**，超出淘汰最旧。
2. **删除粒度**：每条日志**条目整体删除**（多行 traceback 算一条）。
3. **删除按钮**：常驻浅色 `×`，悬停高亮。

## 设计

### 新增模块 `crates/h3-studio/src/log_store.rs`

独立的持久化日志存储，落盘到 `~/.h3-studio/logs.json`，与项目 `state.json` 分离（避免高频日志撑大/污染关键项目状态）。

```rust
pub const MAX_LOG_ENTRIES: usize = 5000;

#[derive(Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: String,          // 稳定 id，用于删除定位：format!("{:016x}-{}", ts_millis, seq)
    pub ts: u64,             // unix 毫秒，排序/保留裁剪用
    pub prompt_id: Option<String>, // 完整 prompt_id，用于按作业过滤；全局行(ws 连接等)为 None
    pub line: String,        // 完整显示文本（含 [short_id] 前缀，保持渲染不变）
}

pub struct LogStore {
    entries: VecDeque<LogEntry>, // 最新在末尾
    #[serde(skip)] dirty: bool,
    #[serde(skip)] seq: u64,
}
```

方法：
- `LogStore::load()` — 读 `~/.h3-studio/logs.json`，反序列化后 prune；失败返回空。
- `save(&self)` — 整文件覆盖写（compact JSON）。
- `append(&mut self, prompt_id: Option<&str>, line: String)` — 生成 id/ts，push_back，prune 到 5000，标 dirty。
- `remove(&mut self, id: &str) -> bool` — retain 过滤，移除则标 dirty。
- `take_dirty(&mut self) -> bool` — 供延迟落盘轮询。
- `entries(&self) -> &VecDeque<LogEntry>` / `len()` — 供渲染。

`prune`：`while entries.len() > MAX_LOG_ENTRIES { entries.pop_front(); }`。

### `app.rs` 改造

- 用 `pub log_store: LogStore` **替换** `ws_log` 字段（消除双数据源）。
- `H3App::new()` 中 `log_store: LogStore::load()`。
- `push_log` 签名改为 `push_log(&mut self, prompt_id: Option<&str>, line: String)`，内部调 `self.log_store.append(...)`。更新全部调用点：
  - ws Connected / Disconnected → `None`
  - ExecStart / Executing / ExecSuccess / ExecError → `Some(&prompt_id)`
  - stop 相关（[app.rs:667/712/741](file:///home/acproject/workspace/rust_projects/comfyui-rust/crates/h3-studio/src/app.rs#L667)）→ 传对应 pid
- 新增 `pub fn delete_log(&mut self, id: &str)`：`if self.log_store.remove(id) { self.log_store.save(); }`（用户主动删除，立即落盘）。
- 延迟落盘：在 `maybe_poll` 内（1.5s 节拍）`if self.log_store.take_dirty() { self.log_store.save(); }`。
- 检查 `main.rs` 是否有退出钩子；若有则补一次 `log_store.save()`，没有则依赖 1.5s 落盘（崩溃最多丢 1.5s 日志，可接受）。

### `screens/queue.rs` 改造

- 数据源从 `app.ws_log` 切到 `app.log_store.entries()`。
- 过滤逻辑：由「字符串前缀匹配」改为「`entry.prompt_id` 经 `short_id()` 后等于 `log_filter`」；`prompt_id == None` 的全局行只在「全部日志」视图出现。
- 行数统计显示过滤后的数量。
- **每条日志渲染为一行**：左侧可选中 `Label`（保持可复制），右侧常驻浅色 `×`（悬停变亮），点击调 `app.delete_log(&entry.id)`。
  - 布局用 `ui.with_layout(Layout::right_to_left(Align::TOP))`：先放 `×`（贴右），再放 `Label`（占满剩余宽度并换行），保证多行 traceback 整块右侧只有一个 `×`。
  - `×` 用 `egui::Button::new(RichText::new("×").color(text3())).frame(false)`，悬停时 egui 自带高亮反馈；若视觉不符再换成 `ui.interact` + painter 自绘（与代码库现有自定义按钮风格一致）。
- **性能保护**：未过滤（全部日志）视图只渲染**最近 1000 条**，并在列表顶部显示「— showing last 1000 of N —」提示；过滤视图渲染该作业全部条目（数量小）。避免 5000 条可换行 Label 每帧全量布局导致卡顿。
- 空状态文案保留（过滤无结果 / 全局无日志）。

### `i18n.rs`

新增：`"Log deleted"` → `"日志已删除"`；「showing last 1000 of {}」对应中文。其余新文案沿用现有 key。

## 涉及文件

- 新增 `crates/h3-studio/src/log_store.rs`
- 修改 `crates/h3-studio/src/app.rs`（字段、new、push_log 签名与调用点、delete_log、延迟落盘）
- 修改 `crates/h3-studio/src/screens/queue.rs`（数据源、过滤、每行删除按钮、显示上限）
- 修改 `crates/h3-studio/src/i18n.rs`（新文案）
- `main.rs` 视情况补退出落盘（可选）

## 实现步骤（依赖顺序）

1. 新建 `log_store.rs`：定义 `LogEntry` / `LogStore` 及 load/save/append/remove/prune/take_dirty。
2. `app.rs`：替换 `ws_log` 字段为 `log_store`，`new()` 中 load；改 `push_log` 签名并更新全部调用点；加 `delete_log`；在 `maybe_poll` 加延迟落盘。
3. `cargo build` 修复编译（此时 queue.rs 仍引用 `ws_log` 会报错——先改 queue.rs 再编译，或两步内完成）。
4. `queue.rs`：切数据源、改过滤、每行加 `×` 删除按钮、未过滤视图限 1000 条 + 提示。
5. `i18n.rs`：补新文案。
6. `cargo build -p h3-studio` 验证。

## 依赖与注意事项

- `short_id` 在 app.rs 和 queue.rs 各有一份相同实现（取前 8 字符），过滤时用 queue.rs 那份，保持一致即可。
- 移除 `ws_log` 前已确认全仓库仅 app.rs / queue.rs 引用，无其它依赖。
- `seq` 在加载后从 0 开始；id 含毫秒时间戳，跨会话不会冲突。
- 日志写入在 UI 线程同步完成（与现有 `state.save()` 同模式），文件小、频率低，无性能问题。

## 验证

- `cargo build -p h3-studio` 通过，无新增错误。
- 手动（用户重启应用）：
  1. 重启后历史日志仍在（持久化生效）。
  2. 跑一个作业 → 日志出现 → 再重启 → 仍在。
  3. 点某行 `×` → 该行立即消失 → 重启后确认已删除。
  4. 按作业过滤 → 只显示该作业日志；在过滤视图删除也生效。
  5. 日志超过 5000 条时最旧的被淘汰（构造 >5000 条或临时调小上限验证）。
  6. 全部日志视图超过 1000 条时显示「最近 1000 条」提示且不卡顿。

## 风险与对策

- **磁盘无界增长**：5000 条上限 + append/load 时 prune，可控。
- **渲染性能**：未过滤视图限 1000 条；过滤视图天然小。若仍卡，后续可引入 egui `ScrollArea::show_rows` 虚拟化（需固定行高，代价较高，暂不做）。
- **退出时未刷盘**：依赖 1.5s 落盘；若 main.rs 有退出钩子则补一次，无则接受最多丢 1.5s。
- **traceback 整块删除**：按用户确认的「条目整体删除」执行，符合预期。
- **logs.json 损坏**：load 失败回退到空 store（不崩溃），与 state.json 容错一致。

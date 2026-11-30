# Storyboard — 三栏生成面板重做 + 横向溢出修复

## 范围
只改 `crates/h3-studio/src/screens/storyboard.rs`（可能提取少量共享绘制到同文件内的私有函数），不动 state / server / 其他屏。对应设计稿 `H3_Studio_Design/06-generation-fl2va.svg`（三栏生成工作室）与 `03-storyboard-editor.svg`（分镜时间线 + 卡片）。

## 用户反馈（两张当前截图）
1. **顶部红框（分镜卡片行）仍横向溢出** —— 根因已定位（见下）。
2. **底部红框（检查器）与设计稿 06 出入大** —— 要按 06-generation-fl2va.svg 改成三栏：左 SHOT CONTEXT / 中 VIDEO PREVIEW / 右 PROMPT；分镜通过顶部时间线切换（时间线芯片已能设置 `selected_shot_id`，保持可用）。

## 根因（问题 1：横向溢出）
`storyboard.rs` 卡片网格循环（`draw` 内）：每张卡后都 `ui.add_space(12.0)`，4 张卡 = 4 个间距 = 48px；但 `col_w = (available_width - 3*12)/4` 只扣了 3 个间距（36px）。结果每行总宽 = `available_width + 12`，比可视区宽 12px → 出现横向滚动条。加上 mod.rs 的 18px gutter，溢出更明显。
**修法**：只在卡片之间加间距（最后一张后不加），`col_w` 保持 `(available_width - 3*12)/4`，行宽恰好等于 `available_width`。

## 设计决策（问题 2：底部重做成三栏）
保留顶部时间线 + 分镜卡片网格（匹配 03-storyboard-editor.svg），把当前 `draw_shot_inspector`（200px 紧凑面板）替换为新的 `draw_generation_panel`：全宽、约 460px 高、三个独立圆角面板（匹配 06 SVG 的三块分离面板）。

### 列宽（全部由 `ui.available_width()` 计算，杜绝固定像素溢出）
设 `W = ui.available_width()`，间距 `g = 16.0`：
- 左 `left_w = (W * 0.21).clamp(260.0, 360.0)` —— SHOT CONTEXT
- 右 `right_w = (W * 0.22).clamp(280.0, 380.0)` —— PROMPT
- 中 `center_w = (W - left_w - right_w - 2*g).max(300.0)` —— VIDEO PREVIEW（吃掉剩余宽度）

窗口最小宽 1180 → 内容区约 1162 → 左 260 / 右 280 / 中 ~606，合理。

### 左栏 SHOT CONTEXT（参照 06 SVG 第 99–135 行）
- 标题 "SHOT CONTEXT"
- 大标题 `S01 · Shot {NN}`，副标题 `shot.title`，等宽行 `{duration}s · {fps}fps · 1920×1080`
- 角色行：取顶层角色库第一个（`app.local.characters.first()`，含 name/role）显示头像圆 + 名字；无角色则显示 "No character attached"
- "REFERENCE ASSETS" 列表：`reference_image`（首帧，tag Image）、`last_frame`（尾帧，tag Image）；有 `output` 再加一项（tag Video）
- "CAPABILITY STATUS"：FL2VA / Ref2VA 标记 SUPPORTED（青色）—— 纯展示，匹配设计稿

### 中栏 VIDEO PREVIEW（参照 06 SVG 第 136–140 行）
- 标题 "VIDEO PREVIEW · first frame + last frame"
- 16:9 大预览井：有 `output` 显示输出视频首帧（点击用 viewer 打开 Output），否则显示首帧图；中央叠加播放按钮（圆 + 三角，indigo 描边）
- 底部小字 `1920×1080 · 25fps · {duration}s`
- 井右下角叠一个尾帧小缩略图（用 `draw_inspector_thumb`，key 含 filename → 修复问题 4 的缓存刷新同样生效），让 FL2VA 首尾帧同屏可见
- 点击大井 → `app.open_viewer`（有 output 用 Output，否则用首帧 Input）

### 右栏 PROMPT（参照 06 SVG 第 141–151 行 + 保留可编辑性）
- 标题 "PROMPT"
- 可编辑多行 `TextEdit`（约 120px 高，匹配 SVG），写回 `shot.prompt` + save
- 信息行 `Duration {duration}s · FPS 25`、`First frame · last frame (FL2VA)`
- 首帧 / 尾帧两个 `ComboBox`（沿用现有 combo 逻辑与 i18n 文案）—— 保持可选不同图片（问题 4 的核心交互）
- 首帧/尾帧小预览（`draw_inspector_thumb`，key 含 filename）
- "Generate Video" 主按钮：沿用当前行为 —— 设 `run_pending_shot_id` + `nav_to(ShotRun)`，便于用户审阅首尾帧后再 Run / Stop（不破坏现有提交流程）
- 状态提示行：Running/Queued 显示进度；Done 显示输出文件名（可点打开 viewer）；FL2VA 但 `last_frame` 未设置时显示 "⚠ last frame not set — will reuse first frame"

### 数据来源（仅用现有字段，不扩 state）
`Shot { id, number, title, mode, duration, status, prompt, reference_image, last_frame, prompt_id, output }` + `app.input_images` + 项目角色列表。06 SVG 里的 "Character reference / REFERENCE ASSETS / CAPABILITY STATUS" 用现有数据映射渲染，无数据的行显示占位文案，不新增 state 字段。

## 验证
1. `CARGO_TERM_COLOR=never cargo build -p h3-studio` 无 error。
2. 不杀用户实例（pid 会变，只杀自己 `HOME=/tmp/h3test` 启动的测试进程）。
3. 冒烟：`HOME=/tmp/h3test DISPLAY=:0 timeout 6 ./target/debug/h3-studio --screen storyboard` → exit 124、无 panic。
4. 代码层确认：卡片行总宽 ≤ available_width；三栏列宽全部由 available_width 派生无固定溢出。
5. 问题 4 回归：首/尾帧 combo 选不同图后，中栏尾帧小缩略图 + 右栏预览刷新（key 含 filename → 重新拉取）。

## 不做
- 不改 ShotRun 屏（保持独立审阅/停止流程）。
- 不扩 state 字段。
- 不动其他屏。

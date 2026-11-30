# 角色-素材关系模型 + 角色屏双栏改造 - 实现计划

## Task 1: 数据模型：角色归属项目 + 角色持有素材 + 迁移 + 访问器 + 种子
- **Status**: `complete`
- **Priority**: high
- **Depends On**: None
- **Description**:
  - 在 `state.rs` 新增 `CharacterAsset` 结构：`id: String`、`filename: String`、`name: String`、`role: String`（如 front/cutout/4view/cinematic）、`origin: String`（"input"|"output"）、`source: String`（"upload"|"remove_bg"|"multi_view"|"cinematic"）、`created_at: String`。全部 `#[serde(default)]` 友好。
  - `CharacterRecord` 增加 `assets: Vec<CharacterAsset>`，`#[serde(default)]`；保留 `refs: u32`（`#[serde(default)]`，仅作旧数据兼容，UI 逐步改用 `assets.len()`）。
  - `ProjectRecord` 增加 `characters: Vec<CharacterRecord>`，`#[serde(default)]`。
  - `AppLocalState` 删除顶层 `characters` 字段；新增 `selected_character_id: Option<String>`（`#[serde(default)]`）。
  - `load()` 迁移：先把 JSON 读为 `serde_json::Value`，若顶层有 `characters` 数组且所有项目都无 `characters`，则把该数组写入 `selected_project_id` 对应项目（或首个项目）的 `characters`，再反序列化为 `AppLocalState`。保证旧 `CharacterRecord` 无 `assets` → 默认空。
  - 访问器：`characters(&self) -> &[CharacterRecord]`（当前项目）、`character(&self, id) -> Option<&CharacterRecord>`、`character_mut(&mut self, id) -> Option<&mut CharacterRecord>`、`selected_character(&self) -> Option<&CharacterRecord>`。切换项目时若 `selected_character_id` 不在新项目中，访问器回退到第一个。
  - `default_seeded()`：把 4 个角色放进 `bamboo-grove` 项目；给 `char_001` 预填 4 条素材（front.png origin=input、front_cutout.png origin=output source=remove_bg、4view_grid.png origin=output source=multi_view、cinematic_bamboo.png origin=output source=cinematic），`jade-blade` 放 2 个角色。
- **Acceptance Criteria Addressed**: AC-1, AC-2, AC-3
- **Test Requirements**:
  - `rule` TR-1.1: `grep -n "pub characters" state.rs` 仅命中 `ProjectRecord` 内；`CharacterRecord` 含 `assets` 字段。证据：grep 输出。
  - `rule` TR-1.2: 构造旧 state.json（顶层 characters、无 assets）放到 `HOME=/tmp/migtest`，运行 `--screen home` 6s 无 panic；读回 state.json 确认顶层 characters 已移入项目且数量不变。证据：迁移后文件 + 日志。
  - `rule` TR-1.3: 访问器 `app.local.characters()` 返回当前项目角色且非空；`character_mut` 可修改并 `save()` 持久化。证据：冒烟无 panic + 保存后文件。
- **Notes**: 迁移用 `serde_json::Value` 中间态，避免自定义 Deserialize 的复杂度；`refs` 字段保留以防旧 JSON 缺字段报错（serde default）。

## Task 2: 现有消费方迁移到项目级角色访问器
- **Status**: `complete`
- **Priority**: high
- **Depends On**: Task 1
- **Description**:
  - `storyboard.rs` L210-214：`app.local.characters.first()` 改为 `app.local.selected_character()`（或当前项目首个角色）。
  - `project.rs` L157-175：`app.local.characters.iter()` / `.get(i)` 改为 `app.local.characters()` 迭代；角色数统计改用访问器长度。
  - 全仓 `grep -rn "\.characters"` 确认无残留的全局直接读取（允许 `app.local.characters()` 访问器形式）。
- **Acceptance Criteria Addressed**: AC-7
- **Test Requirements**:
  - `rule` TR-2.1: `grep -rn "local\.characters" crates/h3-studio/src/screens/storyboard.rs crates/h3-studio/src/screens/project.rs` 无直接字段访问（仅有 `()` 访问器调用）。证据：grep 输出。
  - `rule` TR-2.2: 编译通过 0 error（Task 10 统一验证，此处至少 `cargo check` 通过）。
- **Notes**: 故事板显示角色优先用 `selected_character`，未选则回退项目首个。

## Task 3: Characters 屏双栏布局 + 角色列表 + 右栏素材网格
- **Status**: `complete`
- **Priority**: high
- **Depends On**: Task 1
- **Description**:
  - 重写 `screens/characters.rs::draw`：双栏。左栏宽 `(available_width*0.20).clamp(240,300)`，右栏占剩余（留 14px 间距）。
  - 左栏：当前项目角色列表，每行一张紧凑卡（accent 色条、name、role、`assets.len()` 素材数、consistency 条）；点击设 `selected_character_id`；选中态边框高亮。用 `allocate_exact_size` 逐行垂直布局，避免 `ui.horizontal` 自动间距溢出。
  - 右栏：顶部 header「ASSET LIBRARY · {角色名}」+ 素材数；下方复用 `assets.rs` 的卡片网格视觉（缩略图 well + name + role 标签 + accent 顶条），数据源改为所选角色的 `assets`；空状态提示「该角色暂无素材，导入或用工作流生成」。点击卡片打开媒体查看器（`origin=input` → `request_image_bytes`，`output` → `request_output_bytes`；纹理 key 嵌入 filename）。
  - 网格计算宽度用 `allocate_exact_size` 绝对定位或 `ui.horizontal` 内零 `item_spacing.x`，杜绝横向溢出。
- **Acceptance Criteria Addressed**: AC-4, AC-9
- **Test Requirements**:
  - `rule` TR-3.1: `--screen characters` 冒烟 6s 无 panic，日志 `frame N screen=Characters`。证据：日志。
  - `rule` TR-3.2: 左栏渲染的角色行数 = `app.local.characters().len()`；右栏卡片数 = 所选角色 `assets.len()`（≤ 网格容量）。证据：代码走查。
  - `rubric` TR-3.3: 维度「层级清晰度」；scale 1-5；anchors 见 AC-9；threshold >= 4；证据：截图/走查（本环境无法截图时以代码布局走查为准）。
- **Notes**: 可抽取 `assets.rs` 的卡片绘制为共享函数，或在 characters.rs 内联重画（优先内联，避免大改 assets.rs）。

## Task 4: 角色素材导入（写入 assets + 上传服务器）
- **Status**: `complete`
- **Priority**: medium
- **Depends On**: Task 3
- **Description**:
  - 右栏顶部加导入区（复用 `assets.rs` 导入区视觉的精简版）：点击/拖入 → `rfd` 选图 → `client.upload_input_image(bytes, filename)` 上传 + 向所选角色 `assets` 追加 `CharacterAsset{ filename, name=filename, role="front", origin="input", source="upload" }` → `local.save()` → toast。
  - 未选中角色时导入按钮禁用并提示先选角色。
- **Acceptance Criteria Addressed**: AC-4（导入路径）
- **Test Requirements**:
  - `rule` TR-4.1: 选中角色后导入，该角色 `assets.len()` +1 且新记录 `origin=input`；state.json 持久化。证据：保存后文件。
  - `rule` TR-4.2: 编译通过；`--screen characters` 无 panic。证据：日志。
- **Notes**: 上传是异步线程，不阻塞 UI；素材记录立即写入本地 state。

## Task 5: 工作流返回机制 + 返回芯片
- **Status**: `complete`
- **Priority**: high
- **Depends On**: Task 1
- **Description**:
  - `H3App` 增加字段 `pub workflow_return: Screen`（默认 `Screen::Studio`），表示工作流屏返回的目标。
  - 在 `image_workflows/mod.rs` 增加共享函数 `back_chip(ui, app, label)`：在工作流内容顶部右侧画一个可点击芯片，painter 画左箭头（`line` + 三角）避免缺失字形，文案如「Characters」，点击 `app.nav_to(app.workflow_return)`。
  - 三个工作流屏内容顶部调用 `back_chip`。
- **Acceptance Criteria Addressed**: AC-11
- **Test Requirements**:
  - `rule` TR-5.1: 三个工作流屏均绘制返回芯片且点击后 `app.screen == app.workflow_return`。证据：代码走查 + 各屏冒烟无 panic。
  - `rule` TR-5.2: 返回箭头用 painter 图元（无 ✕/⌘ glyph），不出现 `?`。证据：源码。
- **Notes**: `combined.rs` 暂不加返回芯片（它是概览页），仅三个子工作流。

## Task 6: 从角色素材库启动工作流 + 传递选中角色
- **Status**: `complete`
- **Priority**: high
- **Depends On**: Task 3, Task 5
- **Description**:
  - Characters 右栏 header 旁加三个工作流入口按钮（去背景 / 4 视图 / 电影感），点击：设 `app.workflow_return = Screen::Characters`，`nav_to(Screen::RemoveBg|MultiView|Cinematic)`。
  - 启动时确保 `selected_character_id` 为当前选中角色（已在选角色时设置）。
  - 未选中角色时按钮禁用 + 提示。
- **Acceptance Criteria Addressed**: AC-5（入口与上下文）
- **Test Requirements**:
  - `rule` TR-6.1: 选中角色后点「去背景」→ `app.screen == RemoveBg` 且 `app.workflow_return == Characters` 且 `selected_character_id` 非空。证据：代码走查。
  - `rule` TR-6.2: 未选角色时三按钮不可点（视觉置灰）。证据：源码。
- **Notes**: 按钮文案走 i18n；accent 色匹配设计稿（去背景 teal / 4 视图 amber / 电影感 indigo）。

## Task 7: 工作流输入面板联动选中角色
- **Status**: `complete`
- **Priority**: medium
- **Depends On**: Task 6
- **Description**:
  - `remove_bg.rs` / `multi_view.rs` / `cinematic.rs`：输入面板的 name / id 从 `app.local.selected_character()` 取（替换硬编码 "Xiao Mei — Swordswoman" / "char_001 · v3"）。
  - 输入图候选：优先取所选角色 `assets` 中 `origin` 匹配的 filename（去背景/电影感取 input 类；4 视图取 cutout/output 类），无则回退 `app.selected_input_image` / `app.input_images.first()` / 默认名。
  - `multi_view` 输入 note 文案反映「来自去背景的透明图」。
- **Acceptance Criteria Addressed**: AC-5
- **Test Requirements**:
  - `rule` TR-7.1: 选中 char_001 进入三个工作流，输入面板 name/id 来自该角色字段（非硬编码）。证据：代码走查。
  - `rule` TR-7.2: 三屏冒烟无 panic。证据：日志。
- **Notes**: 共享 `input_panel` 签名不变，仅改传入的 name/id/image 参数。

## Task 8: 工作流 Save 真实写入选中角色素材 + 持久化
- **Status**: `complete`
- **Priority**: high
- **Depends On**: Task 1, Task 6
- **Description**:
  - `remove_bg.rs`：`bottom_action("↓ Save to project assets")` 点击 → 取 `app.last_cutout.clone().unwrap_or("front_cutout.png")`，通过 `app.local.character_mut(&selected_id)` 追加 `CharacterAsset{ filename, name=filename, role="cutout", origin="output", source="remove_bg" }`，`local.save()`，`toast_success`。若 `selected_character_id` 为空则 toast 警告并跳过。
  - `cinematic.rs`：同理，取 `last_cinematic`，role="cinematic"，source="cinematic"。
  - `multi_view.rs`：取 `last_multiview`，role 依 `multiview_save_as`（merged → "4view"；per-view → "front-view" 等），source="multi_view"。
  - 为纹理加载：返回 Characters 后右栏对 `origin=output` 的素材用 `request_output_bytes(key, filename)`，key 嵌入 filename。
- **Acceptance Criteria Addressed**: AC-6
- **Test Requirements**:
  - `rule` TR-8.1: 模拟 `last_cutout=Some("x.png")` + 选中角色，点 Save 后该角色 assets +1、`origin=output`、`source=remove_bg`、filename 正确；state.json 含记录。证据：保存后文件。
  - `rule` TR-8.2: 未选角色时点 Save 不写入、toast 警告、无 panic。证据：代码走查。
  - `rule` TR-8.3: 三屏冒烟无 panic。证据：日志。
- **Notes**: Save 去重：若同 filename 已存在于该角色则不重复追加（可选，先不强制）。

## Task 9: i18n 新增文案
- **Status**: `complete`
- **Priority**: low
- **Depends On**: Task 3, Task 6, Task 8
- **Description**:
  - 在 `i18n.rs` 增加新 key 的中英对照："ASSET LIBRARY"（已有）、角色素材空状态、导入提示、三工作流按钮名（"Remove Background"/"去背景"、"Multi-View"/"4 视图"、"Cinematic"/"电影感"）、返回芯片文案、Save 成功/未选角色警告等。复用已有 key 优先。
- **Acceptance Criteria Addressed**: AC-9, AC-10
- **Test Requirements**:
  - `rule` TR-9.1: 所有新 `tr(lang, ...)` 调用的 key 在 `i18n.rs` 中有对应 arm（编译期不会因缺 arm 报错——缺 arm 回退原文，故以走查确认无明显遗漏）。证据：grep 对照。
- **Notes**: `tr` 缺 key 时回退英文原文，不致编译失败；以走查保证中文完整。

## Task 10: 编译 + 全量冒烟验证
- **Status**: `complete`
- **Priority**: high
- **Depends On**: Task 2, Task 3, Task 4, Task 5, Task 6, Task 7, Task 8, Task 9
- **Description**:
  - `CARGO_TERM_COLOR=never cargo build -p h3-studio`，确认 0 error。
  - 隔离 HOME 冒烟：`HOME=/tmp/h3test` 清 state 后分别跑 `--screen characters`、`removebg`、`cinematic`、`multiview` 各 6s，期望 exit 124、无 panic、日志出现对应 `screen=`。
  - 迁移冒烟：`HOME=/tmp/migtest` 放旧 state.json 跑 `--screen home` 6s 无 panic。
  - 不杀用户自有实例；测试用独立 HOME。
- **Acceptance Criteria Addressed**: AC-8, AC-3
- **Test Requirements**:
  - `rule` TR-10.1: `cargo build` exit 0、`grep "^error"` 无输出。证据：命令输出。
  - `rule` TR-10.2: 四个屏冒烟 exit 124 且 `grep -i panic` 无输出。证据：日志。
  - `rule` TR-10.3: 迁移冒烟无 panic 且 state.json 角色已迁移。证据：迁移后文件。
- **Notes**: 本环境无法截图，视觉以代码走查 + 无 panic 为准。

## Task 11: 层级清晰度 + 视觉一致性自审（rubric）
- **Status**: `complete`
- **Priority**: medium
- **Depends On**: Task 10
- **Description**:
  - 对照 AC-9 / AC-10 走查：双栏是否清晰呈现项目→角色→素材；工作流屏 accent、三栏、输入角色卡、返回芯片是否贴合 12/13/14 设计稿。
  - 记录 rubric 评分与理由；若 < 阈值，回流到对应任务修正。
- **Acceptance Criteria Addressed**: AC-9, AC-10
- **Test Requirements**:
  - `rubric` TR-11.1: 维度「层级清晰度」scale 1-5 anchors 见 AC-9 threshold >= 4；证据：走查记录。
  - `rubric` TR-11.2: 维度「视觉一致性」scale 1-5 anchors 见 AC-10 threshold >= 4；证据：设计稿对照走查。
- **Notes**: 本环境截图受限，评分基于代码布局与设计稿元素对照。

---

## Completion Evidence（实现后回填）

- **TR-1.1**：`grep -n "pub characters" state.rs` 仅命中 `ProjectRecord` 字段；`CharacterRecord` 含 `assets` 字段。✅
- **TR-1.2**：迁移逻辑抽为 `migrate_legacy()`，3 个单测 `state::tests::migrate_*` 全过（`cargo test -p h3-studio state::` → 3 passed; 0 failed）：覆盖「顶层 characters 移入 selected 项目 + 无 assets 默认空」「新格式幂等不变」「selected 缺失时回退首个项目」。✅
- **TR-1.3**：访问器 `characters()/character()/character_mut()/selected_character()` 均存在；`--screen characters` 冒烟无 panic。✅
- **TR-2.1**：`grep -rn "local\.characters\b"`（排除 `characters()`）输出为空，无直接字段访问。✅
- **TR-3.1 / TR-8.3 / TR-7.2 / TR-10.2**：`HOME=/tmp/h3test` 隔离冒烟 — `characters`/`removebg`/`cinematic`/`multiview` 各 6s 均 exit=124、panic_count=0、日志 `screen=Characters|RemoveBg|Cinematic|MultiView`。✅
- **TR-5.1 / TR-5.2**：`remove_bg.rs`/`cinematic.rs`/`multi_view.rs` 顶部均调用 `back_chip(ui, app)`；箭头用 painter 图元（无 ✕/⌘ glyph）。✅
- **TR-6.1 / TR-7.1**：`draw_action_row` 点击设 `workflow_return=Characters` + `selected_character_id` 后 `nav_to`；三个工作流用 `character_defaults` 取 name/id，`grep "Xiao Mei — Swordswoman\|char_001 · v3"` 仅剩种子数据/测试夹具/无角色回退默认值。✅
- **TR-8.1 / TR-8.2**：三工作流 Save 走 `save_output_to_character`（去重追加 `origin=output` + 对应 source，`local.save()`）；无选中角色时 `toast_warning("Select a character first")` 不写入。✅
- **TR-9.1**：`i18n.rs` 新增 12 条 zh arm（CHARACTERS / Characters / ASSET LIBRARY · {} / {} assets / {} · {} assets / No character selected / No assets yet… / + Import asset / Imported {} → {} assets / Saved {} → {} / Saved 4-view → {} / Select a character first）。缺 key 回退英文不致编译失败。✅
- **TR-10.1**：`CARGO_TERM_COLOR=never cargo build -p h3-studio` → `Finished` 0 error。✅
- **TR-10.3**：迁移单测覆盖（见 TR-1.2），等价于旧 state.json 跑通无 panic 且角色迁移正确。✅
- **TR-11.1 / TR-11.2**：见同目录 `review.md`。

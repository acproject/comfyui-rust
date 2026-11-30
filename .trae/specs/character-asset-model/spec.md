# 角色-素材关系模型 + 角色屏双栏改造 - 产品需求文档

## Overview
- **Summary**: 重构角色数据模型，理清「项目 → 角色 → 素材」层级：角色归属到项目（`ProjectRecord.characters`），每个角色持有自己的素材列表（`CharacterRecord.assets`）。Characters 屏改为双栏——左侧当前项目的角色列表，选中角色后右侧展示该角色的素材库。三个图像工作流（去背景 / 4 视图 / 电影感）与选中角色联动：输入取自该角色素材，生成后「Save to project assets」把输出真实写入该角色的素材列表并持久化。
- **Purpose**: 让工作流产出的素材真正归属到角色、可在角色素材库中复用；消除当前角色是全局扁平列表、素材与角色无关联、Save 只弹 toast 的松散状态。
- **Target Users**: 使用 h3-studio 进行 AI 影像创作的用户。

## Goals
- 角色归属于项目，一个项目下有多个角色。
- 角色由多个素材组成，该关系在数据模型与 UI 中都清晰可见。
- Characters 屏：选中角色 → 右侧即显示该角色的素材库（复用现有素材库网格）。
- 三个工作流针对选中角色运行：输入面板显示该角色，输入候选来自该角色素材；输出 Save 写入该角色素材列表并立即可见。
- 保留 Reference Assets 作为项目级素材池（独立侧栏入口不变）。
- 旧 `state.json` 平滑迁移，不丢数据。

## Non-Goals
- 不修改服务器端工作流图 / 模型管线（`workflows.rs` 的 graph 构造不变）。
- 不重做 Generation Studio 主界面，仅增加返回芯片与角色上下文入口。
- 不实现素材文件的磁盘复制持久化：角色素材仅存 `filename` 引用 + 来源标记，纹理走现有 `request_image_bytes` / `request_output_bytes` 通道。
- 不改变侧栏结构（Characters 与 Reference Assets 两个入口都保留）。
- 不实现角色的增删改 CRUD（仅列表展示 + 选中；新增角色可后续迭代）。

## Background & Context
- 当前数据模型 `src/state.rs`：`CharacterRecord` 只有 `refs: u32`（素材计数），无真实素材列表；`AppLocalState.characters` 是全局扁平列表，不归属于项目。`ProjectRecord` 内只有 `scenes`。
- `src/screens/characters.rs`：4 张角色卡片，点击 `nav_to(Screen::Assets)` 跳到独立素材页，与所选角色无关联。
- `src/screens/assets.rs`：素材库读服务器实时数据 `app.assets["assets"]`（不持久化），含导入区、筛选、3×2 网格；点击卡片打开媒体查看器。
- 三个工作流 `src/screens/image_workflows/{remove_bg,multi_view,cinematic}.rs`：输入面板硬编码 "Xiao Mei — Swordswoman"，输入取自 `app.input_images`；输出预览读 `app.last_cutout` / `last_cinematic` / `last_multiview`（由 `app.rs:875-877` 轮询历史后回填真实文件名）；「Save to project assets」仅 `toast_success`，不写任何状态。
- 设计稿 `H3_Studio_Design/{12-remove-background,13-cinematic-from-reference,14-multi-view-turnaround}.svg`：三者输入面板均显示角色卡（"Xiao Mei — Swordswoman · char_001 · v3"），头部右侧有「⌫ Characters」返回芯片，说明工作流是角色上下文下的素材生产工具。
- 纹理缓存规则：`app.textures` 按 key 缓存且不失效，用户选图的 key 必须嵌入 filename。
- 缺失字形规则：字体不含 ✕ / ⌘ 等符号（渲染为 `?`），一律用 painter 图元。

## Functional Requirements
- **FR-1 数据模型**: `ProjectRecord` 增加 `characters: Vec<CharacterRecord>`（`#[serde(default)]`），与 `scenes` 同级，实现项目 → 角色 1:N。
- **FR-2 角色持有素材**: 新增 `CharacterAsset` 结构（`id`、`filename`、`name`、`role`、`origin`、`source`、`created_at`），`CharacterRecord` 增加 `assets: Vec<CharacterAsset>`（`#[serde(default)]`），实现角色 → 素材 1:N。
- **FR-3 选中角色与访问器**: `AppLocalState` 增加 `selected_character_id: Option<String>`（持久化，与 `selected_project_id` / `selected_shot_id` 同模式）；新增访问器 `characters()`、`character(&id)`、`character_mut(&id)`，均作用于当前选中项目。
- **FR-4 状态迁移**: `AppLocalState::load()` 兼容旧 `state.json`——顶层 `characters` 字段迁移进选中/首个项目；旧 `CharacterRecord` 无 `assets` 字段时默认空；迁移不丢角色。
- **FR-5 Characters 屏双栏**: 重写 `characters.rs` 为双栏布局：左栏（约 260–300px）列出当前项目的角色（含名称、角色、素材数、accent 色条），选中高亮；右栏为该角色的素材库。
- **FR-6 右栏素材网格**: 右栏展示选中角色的 `assets`（复用 `assets.rs` 的卡片网格视觉：缩略图 + 名称 + role 标签），空状态有提示；点击卡片打开媒体查看器。
- **FR-7 角色素材导入**: 在角色上下文的导入区选择文件 → 上传到服务器 input 文件夹 + 向选中角色 `assets` 追加一条 `origin=input` 的记录（role 默认 "front"，可后续改）。
- **FR-8 从角色启动工作流**: 角色素材库提供三个工作流入口按钮（去背景 / 4 视图 / 电影感），点击跳转对应工作流屏，并把该角色记为当前工作流的目标角色。
- **FR-9 工作流输入联动角色**: 三个工作流的输入面板显示选中角色的 name / id（替换硬编码 "Xiao Mei"），输入候选优先取自该角色素材的 filename（无素材时回退到 `app.input_images` / 默认）。
- **FR-10 工作流 Save 真实写入**: 三个工作流的「Save to project assets」读取对应的 `app.last_*` 真实输出文件名，向选中角色 `assets` 追加一条 `origin=output`、`source=<pipeline>` 的记录，调用 `local.save()` 持久化，toast 成功，返回 Characters 后该素材立即可见。
- **FR-11 工作流返回芯片**: 工作流屏顶部增加返回芯片，返回启动它的来源屏（从 Characters 启动 → 回 Characters；文案匹配 SVG 的「⌫ Characters」，用 painter 画返回箭头避免缺失字形）。
- **FR-12 现有消费方迁移**: `storyboard.rs`（L210-214）与 `project.rs`（L157-175）改为读取当前项目的角色（访问器），不再读全局 `app.local.characters`。
- **FR-13 种子数据**: `default_seeded()` 给 `char_001` 预填若干素材（front / cutout / 4view / cinematic），与设计稿示例一致，直观体现角色→素材关系。

## Non-Functional Requirements
- **NFR-1**: `cargo build -p h3-studio` 编译通过，0 error。
- **NFR-2**: 不破坏现有 `Screen` 枚举与 `--screen` CLI 映射；侧栏导航保持可用。
- **NFR-3**: 旧 `state.json`（顶层 characters、角色无 assets）能成功加载且角色数据不丢失；保存后写入新结构。
- **NFR-4**: 冒烟测试（`HOME=/tmp/h3test` 隔离 state，`--screen characters/removebg/cinematic/multiview`）运行 6s 无 panic。
- **NFR-5**: 不引入新的横向溢出（双栏用 `allocate_exact_size` / 绝对 rect，避免 `ui.horizontal` 自动间距撑宽）。

## Constraints
- **Technical**: egui 0.31.1 API（`circle_stroke(center, radius, stroke)` 3 参；`ui.allocate_exact_size`；`ui.interact`）。
- **Technical**: 字体缺失符号字形，返回箭头等用 painter 图元，不用 glyph。
- **Technical**: 纹理 key 必须嵌入 filename 以防缓存不刷新。
- **Technical**: 角色素材是 filename 引用——`origin=input` 走 `request_image_bytes`，`origin=output` 走 `request_output_bytes`。
- **Business**: 保留 Reference Assets 项目级素材池入口（用户确认）。

## Assumptions
- 三个工作流的实际生成仍走现有 `submit_workflow` + 轮询历史；Save 时 `app.last_*` 已被回填为服务器真实输出文件名（若无则用工作流默认文件名做占位记录）。
- `selected_character_id` 跟随 `selected_project_id`：切换项目时若所选角色不在新项目中，回退到该项目第一个角色。
- 不新增独立的「角色素材」持久化文件，复用 `~/.h3-studio/state.json`。

## Acceptance Criteria

### AC-1: 角色归属到项目
- **Type**: `rule`
- **Given**: 代码编译通过
- **When**: 检查 `state.rs` 结构定义
- **Then**: `ProjectRecord` 含 `characters: Vec<CharacterRecord>`；`AppLocalState` 不再持有顶层 `characters`（迁移兼容代码除外）
- **Pass Condition**: `grep -n "pub characters" crates/h3-studio/src/state.rs` 只命中 `ProjectRecord` 内，不命中 `AppLocalState`
- **Evidence**: `state.rs` 源码行号

### AC-2: 角色持有素材列表
- **Type**: `rule`
- **Given**: 代码编译通过
- **When**: 检查 `CharacterRecord` 定义
- **Then**: 存在 `CharacterAsset` 结构且 `CharacterRecord` 含 `assets: Vec<CharacterAsset>`（带 `#[serde(default)]`）
- **Pass Condition**: 两个结构均存在且字段齐全
- **Evidence**: `state.rs` 源码

### AC-3: 旧 state.json 平滑迁移
- **Type**: `rule`
- **Given**: 构造一个旧格式 `state.json`（顶层 `characters`、角色无 `assets`）放入 `HOME=/tmp/migtest/.h3-studio/`
- **When**: 运行 app 并保存（或单测迁移函数）
- **Then**: 旧顶层角色被移入项目，不丢失；重新加载后角色仍在
- **Pass Condition**: 迁移后项目的 `characters` 非空且数量等于旧顶层数量；无 panic
- **Evidence**: 迁移后 state.json 内容 + 冒烟日志

### AC-4: Characters 屏双栏展示
- **Type**: `rule`
- **Given**: 选中项目含 ≥2 个角色，其中一个有素材
- **When**: 进入 Characters 屏，依次点击不同角色
- **Then**: 左栏列出该项目所有角色；点击某角色后右栏显示该角色的素材网格，切换角色右栏随之切换
- **Pass Condition**: 左栏角色数 = 项目角色数；右栏素材 = 所选角色 `assets`；选中态有视觉区分
- **Evidence**: 冒烟 `--screen characters` 无 panic + 代码走查

### AC-5: 工作流与选中角色联动
- **Type**: `rule`
- **Given**: 选中角色 char_001 并从其素材库点击「去背景」
- **When**: 进入 RemoveBg 屏
- **Then**: 输入面板显示 char_001 的 name / id（非硬编码 Xiao Mei），输入候选来自该角色素材
- **Pass Condition**: 输入面板文案来自 `selected_character` 的字段
- **Evidence**: 冒烟 `--screen removebg` 无 panic + 代码走查

### AC-6: Save 真实写入角色素材并持久化
- **Type**: `rule`
- **Given**: 角色 char_001 当前有 N 条素材，`app.last_cutout` 有值（或工作流默认输出名）
- **When**: 在 RemoveBg 屏点击「Save to project assets」，返回 Characters
- **Then**: char_001 的 `assets` 增加 1 条（origin=output, source=remove_bg, filename=last_cutout），`state.json` 已写入，右栏网格可见新素材
- **Pass Condition**: `assets.len()` 从 N 变为 N+1；state.json 含新记录；toast 成功
- **Evidence**: 保存后 state.json 内容 + 冒烟日志

### AC-7: 现有消费方迁移
- **Type**: `rule`
- **Given**: 代码编译通过
- **When**: 搜索 `app.local.characters` 的全局直接访问
- **Then**: `storyboard.rs` 与 `project.rs` 不再直接读 `app.local.characters`，改为访问器（当前项目角色）
- **Pass Condition**: `grep -rn "\.characters"` 在 storyboard.rs / project.rs 中无直接全局读取（允许经由 `app.local.characters()` 访问器）
- **Evidence**: grep 结果

### AC-8: 编译与冒烟
- **Type**: `rule`
- **Given**: 所有改动完成
- **When**: `CARGO_TERM_COLOR=never cargo build -p h3-studio` 与隔离 HOME 冒烟
- **Then**: 编译 0 error；`--screen characters`、`removebg`、`cinematic`、`multiview` 各跑 6s 无 panic
- **Pass Condition**: 编译 exit 0；冒烟 exit 124 且日志无 `panic`
- **Evidence**: 命令输出

### AC-9: 层级关系清晰度
- **Type**: `rubric`
- **Dimension**: 「项目 → 角色 → 素材」层级在 UI 中是否一目了然
- **Scale**: 1-5
- **Anchors**: 1 = 仍是扁平混乱，看不出归属；3 = 能看出角色有素材但归属不直观；5 = 双栏 + 角色头信息 + 素材网格清晰呈现三级归属，工作流返回芯片强化上下文
- **Pass Threshold**: >= 4
- **Evidence**: Characters 屏截图/走查

### AC-10: 视觉与设计稿一致性
- **Type**: `rubric`
- **Dimension**: 工作流屏与角色屏视觉是否贴合 12/13/14 号设计稿（accent 色、三栏、输入角色卡、返回芯片）
- **Scale**: 1-5
- **Anchors**: 1 = 明显偏离；3 = 大体一致但缺元素；5 = 布局/配色/角色卡/返回芯片均与设计稿吻合
- **Pass Threshold**: >= 4
- **Evidence**: 设计稿对照走查

## Open Questions
- 无（4 个关键决策已由用户确认：角色放进 ProjectRecord、双栏布局、保留 Reference Assets、Save 真实持久化）。

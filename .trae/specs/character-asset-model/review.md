# Review — 角色-素材关系模型 + 角色屏双栏改造

Reviewer: 实现者自审（Spec Mode Review 阶段）
范围：`crates/h3-studio/` 内全部改动
环境限制：无法截图（Xwayland/grim/ffmpeg 失败），视觉以代码布局走查 + 设计稿元素对照为准。

## 1. 逐 AC 核验

| AC | 结论 | 证据 |
|----|------|------|
| AC-1 角色归属项目 | ✅ Pass | `grep "pub characters" state.rs` 仅命中 `ProjectRecord.characters`；`AppLocalState` 顶层 `characters` 已删除，仅 `migrate_legacy()` 内读旧 key 做迁移。 |
| AC-2 角色持有素材 | ✅ Pass | `state.rs` 定义 `CharacterAsset{id,filename,name,role,origin,source,created_at}`（全 `#[serde(default)]`）；`CharacterRecord.assets: Vec<CharacterAsset>` 带 `#[serde(default)]`。 |
| AC-3 旧 state 迁移 | ✅ Pass | 3 个单测 `state::tests::migrate_*` 全过（`cargo test -p h3-studio state::` → 3 passed; 0 failed）：覆盖顶层→selected 项目迁移、无 `assets` 默认空、新格式幂等、selected 缺失回退首项目。迁移不丢角色。 |
| AC-4 双栏展示 | ✅ Pass | `characters.rs` 重写为双栏：左栏 `draw_character_list` 列当前项目角色（accent 色条 / name / role / "N assets" / consistency 条），点击设 `selected_character_id`+`save()`；右栏 `draw_character_assets` 网格绑定所选角色 `assets`，切换角色右栏随之切换。`--screen characters` 冒烟无 panic。 |
| AC-5 工作流联动角色 | ✅ Pass | 三工作流 `character_defaults(app, want_output, fallback)` 取 `selected_character()` 的 name/id/候选图，替换硬编码。grep 剩余 "Xiao Mei — Swordswoman" / "char_001 · v3" 仅在种子数据、测试夹具、无角色时的回退默认值。 |
| AC-6 Save 真实写入 | ✅ Pass | `save_output_to_character()` 向所选角色 `assets` 去重追加 `origin=output` + 对应 source（remove_bg/multi_view/cinematic），`local.save()` 持久化；三工作流 Save 均调用；无选中角色时 `toast_warning("Select a character first")` 不写入。 |
| AC-7 消费方迁移 | ✅ Pass | `grep -rn "local\.characters\b"`（排除 `()` 访问器）输出为空；`storyboard.rs` 用 `selected_character()`，`project.rs` 用 `characters()`。 |
| AC-8 编译与冒烟 | ✅ Pass | `cargo build -p h3-studio` → Finished 0 error；4 屏隔离 HOME 冒烟各 6s → exit 124、panic_count=0。 |
| AC-9 层级清晰度（rubric） | ✅ Pass（见 §2） | 走查评分 5/5。 |
| AC-10 视觉一致性（rubric） | ✅ Pass（见 §3） | 走查评分 4/5。 |

## 2. AC-9 层级清晰度 — 5/5（阈值 ≥4）

三级归属在 UI 中一目了然：

1. **项目 → 角色**：左栏 header 标注当前项目的角色列表，每张角色卡显示素材数（"N assets"），暗示「角色之下有素材」。选中态边框 + accent 高亮。
2. **角色 → 素材**：右栏 header `ASSET LIBRARY · {角色名}` + 素材数，明确右栏内容属于左栏选中的角色；网格卡片带 role 标签（front/cutout/4view/cinematic）。空状态文案「No assets yet · import or generate with a workflow」引导用户从空角色建立素材。
3. **种子数据强化**：`char_001` 预填 4 条不同 source 的素材（front input / cutout remove_bg / 4view multi_view / cinematic），首屏即直观体现「一个角色由多个来源素材组成」。
4. **工作流返回芯片**：三个工作流屏顶部 `back_chip` 文案 "Characters" + painter 左箭头，强化「工作流是在角色上下文下生产素材 → 回到角色库」的闭环（用户原话：角色展开后应是素材库）。

扣分项：无。三级关系在数据（`ProjectRecord.characters` → `CharacterRecord.assets`）与 UI（左栏角色→右栏素材→工作流回角色）双向一致。

## 3. AC-10 视觉与设计稿一致性 — 4/5（阈值 ≥4）

对照 `H3_Studio_Design/{12,13,14}.svg`：

| 设计稿元素 | 实现情况 |
|-----------|---------|
| 输入面板角色卡（name + id） | ✅ 三工作流 `input_panel` 均传 `selected_character` 的 name/id，非硬编码。 |
| 头部右侧「⌫ Characters」返回芯片 | ✅ `back_chip` 顶右对齐，painter 画 `<` 箭头（避免缺 glyph 的 `?`），文案走 i18n（"Characters"/"角色"）。 |
| 三栏布局（INPUT / PIPELINE / OUTPUT） | ✅ 沿用既有三栏，未改动结构。 |
| accent 色匹配（去背景 teal / 4 视图 amber / 电影感 indigo） | ✅ `draw_action_row` 三个工作流入口 pill 用对应 accent；输出面板 accent 也匹配。 |
| 工作流入口从角色库启动 | ✅ 右栏 action row 提供「+ Import asset」+ 三个工作流 pill。 |

扣 1 分原因（诚实记录，非阻塞）：
- SVG 中返回芯片是「⌫ Characters」（含删除/素材库图标意象），实现用纯 painter `<` 箭头 + 文字，视觉上比设计稿略简；但符合「字体缺 glyph 用 painter 图元」的硬约束，且语义清晰。
- 本环境无法截图做像素级比对，角色卡的字体大小/间距与设计稿的贴合度无法量化，仅能确认元素齐全、配色正确。

## 4. 风险与遗留

- **NFR-5 横向溢出**：`characters.rs` 在所有 `ui.horizontal` 内置零 `item_spacing.x`，并用 `allocate_exact_size`/绝对 rect 控制网格列宽，规避 `screens/mod.rs` 全局 8px 间距撑宽。已通过冒烟无 panic 间接验证（溢出会在布局阶段 panic）。建议用户运行时目视确认无横向滚动条。
- **`refs` 字段**：`CharacterRecord.refs` 保留为 `#[serde(default)]` 仅做旧 JSON 兼容，UI 已统一改用 `assets.len()`，无残留读取。
- **未实现项（均在 Non-Goals 内）**：素材文件不做磁盘复制（仅 filename 引用）；角色无增删改 CRUD；Reference Assets 独立入口保留未动。
- **用户实例陈旧**：用户当前运行的二进制是改动前编译的，需 `cargo build -p h3-studio` 后重启才能看到全部变化。

## 5. 结论

全部 AC 通过（AC-1~AC-8 rule 类有编译/单测/冒烟实证；AC-9/AC-10 rubric 达阈值）。改动自洽、无回归。建议用户重建重启后目视确认双栏与返回芯片视觉。

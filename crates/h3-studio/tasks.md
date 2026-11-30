# Storyboard 三栏生成面板 — 任务

| # | 任务 | 文件 | 状态 |
|---|------|------|------|
| 1 | 修卡片网格横向溢出：最后一张卡后不加 `add_space(12)`，使行宽 = available_width | `storyboard.rs` draw() | pending |
| 2 | 新增 `draw_generation_panel`：三栏布局容器（左/中/右列宽由 available_width 派生） | `storyboard.rs` | pending |
| 3 | 左栏 SHOT CONTEXT：分镜标题/时长/角色/引用素材/能力状态 | `storyboard.rs` | pending |
| 4 | 中栏 VIDEO PREVIEW：16:9 大预览 + 播放按钮 + 尾帧小缩略图（key 含 filename）+ 点击开 viewer | `storyboard.rs` | pending |
| 5 | 右栏 PROMPT：可编辑 prompt + 首/尾帧 ComboBox + 小预览 + Generate Video + 状态提示 | `storyboard.rs` | pending |
| 6 | 用 `draw_generation_panel` 替换 `draw` 末尾的 `draw_shot_inspector` 调用 | `storyboard.rs` | pending |
| 7 | `cargo build -p h3-studio` 无 error + 冒烟无 panic | — | pending |

## 注意
- 不杀用户实例；测试用 `HOME=/tmp/h3test` 独立 state，只杀自己的 PID。
- 首/尾帧预览纹理 key 必须含 filename（沿用已修复的 `insp-{id}-{which}|{filename}`），保证切换刷新。

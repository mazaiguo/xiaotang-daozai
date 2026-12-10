# 内置 herdr 提醒与智谱额度插件

日期：2026-12-09 · 分支：`feat/builtin-herdr-zhipu`

## 目标

把 `Desktop\herdr-daozai` 的两个岛仔插件内置进本体，随程序分发、开箱即用：

- `herdr.alerts`（Herdr Agent 提醒，1.3.0 → 1.4.0）：herdr agent 状态独立页 + 岛面常驻彩色数字 + blocked/done 系统提醒。
- `localuser.zhipu-quota`（智谱额度，1.3.3）：智谱 5h 窗口剩余独立页 + 岛面常驻大字。

同时把 herdr 的系统提醒改为**以正文推送**：即使全局「显示通知正文」开关关着（本机 `notification_preview=0`），herdr 提醒也直接显示标题和正文内容，不再出现「通知正文已隐藏」「收到新通知」。

## 内置机制方案对比

| 方案 | 做法 | 优点 | 缺点 | 结论 |
|---|---|---|---|---|
| 预置安装记录 | 插件包内嵌进程序，启动时若无安装记录则写入 `local-plugins` 记录（启用 + 默认授权），有记录则按版本原地升级包 | 复用现有插件全链路（设置、授权、卸载、页面管理、常驻），无新增 UI 概念 | 需处理版本升级、卸载尊重（墓碑） | **采用** |
| 宿主内置类别 | 新增「内置插件」只读通道，独立于 LocalPlugins | 不可卸载 | 与现有结构并行，改动面大；用户无法停用 | 否 |
| 官方集市上架 | 走集市目录分发 + 首启自动安装 | 分发灵活 | 需要网络，首包体验差；集市面向三方生态 | 否 |

### 预置安装细节

- 资源放 `assets/builtin-plugins/<id>/{plugin.json,main.js,cover.png,LICENSE}`，`include_str!/include_bytes!` 内嵌（对齐 `assets/builtin-usb-receivers.json` 先例）；经 `Manifest::decode` + `CoverPng::decode` + `Package::from_entry` 在内存构造包，完全复用清单校验。
- 新模块 `spike/builtin.rs`；启动时（`app.rs` 构造插件宿主后）执行 `ensure_builtin`：
  - 记录不存在（含损坏记录自愈）且不在墓碑表 → 全新安装：`enabled=true`、默认数据源授权；
  - 记录存在且已装包、内嵌版本更新 → 原地升级包，保留设置值、私有存储、授权、启用开关，并转由内嵌通道维护（重装不再依赖原路径）；
  - 记录存在但已「保留数据卸载」（`package=None`）→ 不动；
  - 用户曾彻底卸载（删除数据）→ 写入墓碑表 `builtin-removed.json`，之后不再自动装；手动从任意路径重装同 ID 仍可用（内置记录重装时恢复默认授权）。
- 默认数据源授权只属于宿主内嵌的插件（宿主代码写死，不进清单，三方插件不享受）：
  - `herdr.alerts` → 授权文件 `%LOCALAPPDATA%\herdr-daozai-bridge\status.json`
  - `localuser.zhipu-quota` → 授权回环地址 `http://127.0.0.1:3425/v1/magpie/quotas/cards`（`/v1/magpie/quotas/cards` 快照，不触发上游刷新）
  - 取代原 `set_default_source.py` 的本机预置职责。

## 正文推送方案对比

| 方案 | 做法 | 结论 |
|---|---|---|
| 新能力 `notice.body` | 清单声明 `notice` + `notice.body`；宿主对该插件的提醒跳过内容隐藏，横幅直接显示正文 | **采用**：通用机制，走能力表校验，以后其他插件可声明 |
| 全局放开 | 所有插件提醒一律显示正文 | 改变「显示通知正文」防泄露开关的语义，波及全部插件，否 |
| 按 ID 特判 | 宿主硬编码 `herdr.alerts` | 不可扩展，否 |

### 正文推送细节

- `spike/capabilities.rs` 增加 `notice.body`（js · Helper），声明它必须同时声明 `notice`。
- `Completion` 增加 `push_body` 字段，`take_script_notices` 按清单能力填充；messenger 来源恒为 false。
- `src/plugin_notice_ui.rs`：
  - 接收与每帧隐藏内容时，`push_body` 提醒不隐藏标题和正文（锁屏同样显示）；
  - 横幅第二行显示正文首行（无正文时回退提醒标题），「查看详情」始终可用；
  - 详情页正文不再受预览开关影响；
  - 岛下内容卡按消息卡样式排布（来源名与「✕」顶行、标题单独一行、正文居中、操作按钮沉底），只能人工关闭（「✕」或 Esc），点其他窗口不再自动收起。

## 插件改动

- `herdr.alerts`：清单加 `"notice.body"` 能力，版本升 1.4.0；脚本不变（正文已在 `body`，40 字截断够用）。
- `localuser.zhipu-quota`：1.3.3 原样内置（不发提醒）。
- 插件 ID 保持不变，已有机器的设置、授权、私有存储、常驻顺序无缝延续。

## 资源预算

- 代码：`spike/builtin.rs` 新模块约 150 行；`spike/local.rs` 挂钩约 40 行；`capabilities.rs` 约 6 行；`plugin_notice.rs`、`plugin_interactions.rs` 约 12 行；`plugin_notice_ui.rs` 约 15 行。
- 包体积：两份 cover.png（36 KiB + 25 KiB）+ 两份 main.js（约 15 KiB）+ 两份清单，合计约 80 KiB。
- 测试：内置生命周期测试与正文推送 UI 测试约 200 行。
- 文档：`docs/plugins/sdk-v1-design.md` 补 `notice.body` 能力；新增本文档；CHANGELOG 随下次发版。

## 验证

- CI（Windows）跑 `cargo test --all-targets --features record,sdk-js,sdk-material`；本机只做 `cargo check` 编译检查，不跑测试。
- `daozai.exe --plugin-test` 校验两个内置清单（CI 打包脚本覆盖）。
- 本机验收：装新版后两插件出现在「已安装」且已启用；herdr 状态页、常驻数字正常；`notification_preview=0` 下 herdr 提醒横幅与详情都显示正文。

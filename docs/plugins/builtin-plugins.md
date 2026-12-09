# 内置插件

岛仔随本体分发少量官方插件：内容内嵌进程序，首次启动自动安装并启用，后续随版本升级。用户可在「设置 → 插件 → 已安装」像普通插件一样停用、卸载和管理它们。

当前内置：

| 插件 | 归属 | 数据源 | 说明 |
|---|---|---|---|
| `herdr.alerts`（Herdr Agent 提醒） | status | 本机文件 `%LOCALAPPDATA%\herdr-daozai-bridge\status.json` | herdr 的 agent 状态独立页、岛面常驻彩色数字；agent 转入 blocked/done 时弹提醒，声明 `notice.body` 以正文推送 |
| `localuser.zhipu-quota`（智谱额度） | status | 本机回环 `http://127.0.0.1:3425/v1/magpie/quotas/cards` | 智谱 5 小时窗口剩余独立页与岛面常驻大字，读 magpie 本机缓存快照，不触发上游刷新 |

## 行为约定

- 安装记录与手动安装完全一致，存放在配置目录的 `local-plugins` 子目录；设置、数据源授权、私有存储、常驻顺序都走既有链路。
- 默认数据源授权只属于内置插件，由宿主预置，不开放给集市或本地安装的其他插件。
- 已安装的内置插件在嵌入包版本更新时原地升级：保留启用开关、已保存设置、私有数据和授权；手动装过同 ID 的插件不被降级。
- 「保留数据卸载」后重启不会自动重装。彻底卸载会记录墓碑（`builtin-removed.json`），之后也不再自动装回；手动从任意路径重装同 ID 即撤销墓碑。
- herdr 前置：本机运行 herdr 桌面应用（含 `hc` CLI）和状态桥（20 秒轮询 `hc ls --json` 写入快照文件）。智谱额度前置：本机 magpie 网关在默认端口运行。

设计与方案取舍见[内置插件计划](builtin-plugins-plan.md)。

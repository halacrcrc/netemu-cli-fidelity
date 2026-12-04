# VRP 配置视图证据升级 + `interface` 过滤 + 终端行编辑 实施记录

- 日期：2026-11-20
- 仓库：`e:\网络命令\netemu`，分支 `main`
- 起点：`9c81e42 fix: 修复 VRP 终端问号上下文帮助`（工作区干净）
- 结束状态：**未提交、未推送**（`HEAD` 仍为 `9c81e42`，改动全部在工作区）
- 触发问题（用户反馈）：
  1. `display current-configuration` 输出附带 `[netemu] 平台能力或输出证据不足…`，要求**补官方证据**后升到 `DocumentationOnly`；
  2. `[SW1]dis cur int g0/0/1` 报 `Error: Too many parameters found at '^' position.`；
  3. CLI **不支持方向键移动光标**；
  4. （同批）终端面板希望**可上下拖动**以放大 CLI 区域。

---

## 1. 改动清单

```
 crates/cli-engine/src/spec.rs                  | 双维度判定：capability-only + Inspection.output + JudgeInput.output
 crates/cli-dialects/src/specs.rs               | SpecRow.output / row_out! 宏 / 官方证据常量 / 7 行双维度登记
 crates/cli-dialects/src/huawei.rs              | display current-configuration 增加 interface 子节点
 crates/cli-dialects/src/lib.rs                 | 新增 show_running_config_if；运行时提示按维度分化
 crates/sim-wasm/src/lib.rs                     | inspection JSON 暴露 output 维度
 crates/cli-dialects/tests/stage2c_flows.rs     | 新增双维度 + interface 过滤回归测试
 crates/cli-dialects/tests/stage4a_comware.rs   | Comware 配置视图收紧为 capability-only（收紧，非放宽）
 web/src/lib/sim.ts / components/CourseView.svelte | 类型 + 标签映射（capability-only / 半勾 / 输出维度展示）
 web/src/components/TerminalPanel.svelte        | 面板高度拖动 + 行内光标编辑
 web/src/lib/i18n-dict.ts                      | term.resize / course.support.capabilityOnly / course.output 文案
 docs/cli-fidelity/vrp-config-view-and-line-editing-record.md  | 本记录
```

---

## 2. 证据升级（路线 1）

### 2.1 取得的官方正文

| 项 | 内容 |
|---|---|
| 文档 | Huawei **CX110 and CX31x Series Switch Modules V100R001C00 Configuration Guide - Command Reference** |
| 页 | `display current-configuration`（doc id `EDOC1000053358`，路径 `YEF0907R`） |
| URL | `https://support.huawei.cn/hedex/api/pages/EDOC1000053358/YEF0907R/26/resources/en-us_cliref_0133017920.html` |
| 访问/核验 | 2026-11-20，**全文正文**（非搜索摘要） |
| 命令功能 | 显示系统当前生效配置；与缺省一致的参数不显示 |
| 命令格式（逐字） | `display current-configuration [ configuration [ configuration-type [ configuration-instance ] ] | interface [ interface-type [ interface-number ] ] | all | inactive ]` |
| 命令视图 | **全部视图**（All views），缺省级别 3 |
| 使用指南 | 检查已配置参数是否生效；输出可用正则过滤；`all` / `inactive` 处理未运行单板 |
| 举例 | `display current-configuration \| include vlan`、`display current-configuration configuration ftp`，**示例输出以 `#` 分隔、以 `return` 结尾** |

> 说明：`support.huawei.com/enterprise/...` 原文档页与 Web Archive 均被安全校验/未存档挡住，改用华为另一官方域 `support.huawei.cn` 的 HedEx 静态页取得全文。URL、版本、访问日期均已写入 `specs.rs` 常量 `HUAWEI_CFG_VIEW_DOC`。

### 2.2 双维度模型（能力证据 / 输出证据）

原模型每行只有一个 `evidence`，把"命令存在"与"输出逐字保真"绑在一起：要么整行待验证（连命令能力都不敢承认），要么整行完整支持（默认输出也保真）。本次拆成两个维度：

| 维度 | 字段 | 语义 |
|---|---|---|
| 能力 | `SpecRow.evidence`（沿用原名） | 语法/模式/平台语义是否有据；决定能否宣称"平台支持" |
| 输出 | `SpecRow.output: Option<EvidenceLevel>`（新增） | 渲染输出是否有据；`None` = 未单独声明（沿用能力口径，不额外宣称、不额外告警） |

判定（`cli_engine::spec::judge`）：

| 组合 | 结果 |
|---|---|
| 能力证据不足 | `Executed` + `pending-verification`（不变） |
| 能力有据、输出显式未验证 | `Executed` + **新增 `capability-only`**（`passed=false`） |
| 能力与输出都有据 | `full-support`（不变） |

新增支持标签 `capability-only`（"能力已确认 / 输出待验证"），课程表半勾 `✓*`，并同时展示两个维度：`证据: DocumentationOnly · 输出 Unverified`。
运行时提示也随之分化：能力不足仍是原提示；**能力已证、输出未证**改为 `[netemu] 命令能力已确认；输出格式证据不足，不宣称与真机逐字一致`。

### 2.3 规格变更

VRP 三行（`exec/` `config/` `if/` + `display/current-configuration`）与三行 `.../interface`，以及 Comware 的 `exec/display/current-configuration`：

| 字段 | 变更前 | 变更后 |
|---|---|---|
| evidence | `PENDING_OUTPUT`（VRP）/ `DOC`（Comware） | `DOC`（能力：官方正文确认） |
| output | —（无此维度） | `Some(Unverified)`（输出：本机渲染是子集） |
| references | VRP `&[ADR_D12]`；Comware `&[CW_CFG_VIEW, ADR_D12]` | VRP 增加 `HUAWEI_CFG_VIEW_DOC`；Comware 不变 |
| contract | VRP"从 DevSummary 实时渲染…"；Comware"…逐字输出待验证" | 明确写成"能力：…；输出：本机渲染为字段级子集（无 `#` 分隔与版本头）" |

**边界（写进 contract，不隐瞒）**：官方正文证明的是**命令功能、格式、视图与语义**；本项目输出仍是**字段级子集**——不产生 `#` 分隔符、版本头、`sysname` 段与 `return` 结尾，因此输出维度登记为 `Unverified`，**不宣称逐字一致**，也不再算"完整支持"。

> 顺带的收紧：Comware 配置视图原先靠 `evidence=DOC` 直接算 `full-support`，但其 contract 自己就写着"逐字输出待验证"——本次按同一口径登记 `output=Unverified`，课程表从"完整支持"变为"能力已确认 / 输出待验证"（`stage4a_profile_inspection_is_layered_pure_and_dual_channel` 相应收紧，**不是放宽**）。

### 2.4 与既有证据表 E4 的关系

`docs/cli-fidelity/stage0-stage1-implementation-record.md` 的 E4 原先把 `show running-config` / `display current-configuration` **一并**记为 `Unverified`（理由：无官方正文/设备样本），并且把"命令有效"与"逐字输出"绑在一起。
双维度后：

- **VRP `display current-configuration`**：能力 `DocumentationOnly`（官方正文已核验）+ 输出 `Unverified` → `capability-only`；
- **Comware `display current-configuration`**：能力 `DocumentationOnly`（原有 CW_CFG_VIEW 引用）+ 输出 `Unverified` → 同为 `capability-only`（原先是 `full-support`）；
- **IOS `show running-config`**：能力仍 `Unverified`（无官方正文/样本）→ 仍 `pending-verification`，行为不变。

按"历史实施记录不回写"的约定，本记录只声明取代关系，未改动 E4 原文；建议复核方在证据表中加一条指向本记录的指针。

---

## 3. `display current-configuration interface <name>`（修复 Too many parameters）

### 3.1 原因

命令树中 `current-configuration` 只有 `.run(show_running_config)`、没有子节点，因此官方格式里的 `interface …` 被解析成多余参数 → `Error: Too many parameters found at '^' position.`（VRP 原文错误）。

### 3.2 实现

| 层 | 改动 |
|---|---|
| 命令树（`huawei.rs`） | `current-configuration` 下新增 `interface` 子节点 + 参数 `ParamKind::IfName`（名 `if`），挂 `cmd::show_running_config_if` |
| handler（`lib.rs`） | 复用 `show_running_config` 的同源渲染，按 `interface <canonical>` 头行裁剪出该接口块（含缩进行，到 `quit` 为止），**不新建第二套渲染** |
| 规格（`specs.rs`） | 新增 3 行：`exec/` `config/` `if/display/current-configuration/interface`，shape `lit:interface|p[0.if-name]`，`Effect::Query`，`DOC`，`strict=false` |

### 3.3 支持的语法范围（不夸大）

- 支持：`display current-configuration interface <name>`，name 可为全名 `GigabitEthernet0/0/1` 或缩写 `g0/0/1`（二者输出逐字相同，已测）。
- **不支持**：裸 `interface`（列出全部接口）、`interface <type> <number>` 两段形式、`| include/filter`、`all` / `inactive`。这些官方格式存在但本项目未实现，规格 contract 已写明只做单参形式。
- 接口名解析不到（不存在）：**返回空输出，不编造厂商报错文本**（无证据的错误文案一律不造）。该行为已写成测试断言。

---

## 4. 终端行内光标编辑（方向键）

`TerminalPanel.svelte` 的编辑器原先是"只在行尾追加"，`←/→/Home/End/Delete` 全部被当控制序列丢弃。

### 4.1 支持的操作

| 键 | 行为 |
|---|---|
| `←` / `→`（含 `ESC O D/C`） | 光标左右移动，不改内容 |
| `Home` / `Ctrl+A`、`End` / `Ctrl+E` | 跳到行首 / 行尾 |
| `Backspace` | 删除**光标左侧**字符 |
| `Delete`（`ESC[3~`） | 删除**光标处**字符 |
| 可打印字符 | 插入到光标处（行尾走快路径，不整行重绘） |
| `↑` / `↓` | 历史记录（保持原行为，候选行光标置于行尾） |
| `Tab` / `?` | 补全 / 帮助后**同时恢复光标位置** |

### 4.2 实现要点与踩到的坑

- `Editor` 增加两个状态：`cursor`（逻辑光标）与 `drawn`（**已绘制**的输入长度）。
- 清行必须按 `drawn` 退格，**不能**按新缓冲区长度：首版按 `buffer.length` 清行，`Home` 后在行首插入会**多退一格、吃掉提示符的 `>`**（浏览器实测到 `<Router1display …`）。改为 `redrawWith(ed, backToEnd)` + `drawn` 后修复，复验为 `<Router1>display ip interface brief`。

---

## 5. 终端面板高度可拖动（同批改动）

- 上边缘 11px 拖动条（视觉线 1px，hover/focus 高亮 `--accent`），`cursor: row-resize`；双击复位。
- 高度存 `localStorage['netemu.termHeight.v1']`；范围 `[120, 视口 80%]`；`↑/↓` 步进 24px、`Home` 复位（`role="slider"` + `aria-valuenow`，未新增 a11y 警告）。
- xterm 依靠既有 `ResizeObserver` + FitAddon 自动重排（实测 260→445 时行数 13→24）。
- i18n：新增 `term.resize`（中/英）。

---

## 6. 门禁（真实输出）

| # | 命令 | 结果 |
|---|---|---|
| 1 | `cargo clippy --workspace --all-targets -j 1 -- -D warnings` | ✅ 0 warning / 0 error |
| 2 | `cargo test --workspace -j 1` | ✅ **357 passed / 0 failed / 53 二进制**（基线 356 → +1 新增测试） |
| 3 | `cargo test -p cli-dialects --test stage3a_cmdmap stage3a_cmdmap_probe_rejected_rows` | ✅ `TOTAL_ROWS=449 REJECTED=0` |
| 4 | `wasm-pack build crates/sim-wasm --target web …` | ✅ `net_sim_bg.wasm` **1,769,386 B**（wasm-opt 正常） |
| 5 | `pnpm --dir web run check` | ✅ 0 错误 |
| 6 | `pnpm --dir web run build` | ✅ `index-BZ8SIE6y.js` 916,772 B / `net_sim_bg-D0gLnDjw.wasm`（保留既有 `>500 kB` 警告） |

格式：`rustfmt --edition 2021 --check` 对 `specs.rs` / `stage2c_flows.rs` 通过（后者已按 rustfmt 重排）；`huawei.rs` 与 `lib.rs` 本机 `rustfmt` 仍挂起（既有环境问题，未借 CI 绕过、未格式化无关文件）。

新增/收紧的测试：

- `stage2c_flows.rs::vrp_config_view_interface_filter_and_documented_evidence`：全量视图的提示已分化为"输出格式证据不足"、不再报"平台能力"；`inspect` 返回 `capability-only`（`evidence=DocumentationOnly` / `output=Unverified` / `passed=false`）；单接口过滤、缩写=全名、不存在接口返回空且无伪造报错；IOS 仍提示待验证。
- `cli-engine/src/spec.rs` 内 `judge` 单测：新增"能力有据 + 输出未验证 → capability-only"与"输出有据 → full-support"两断言。
- `stage4a_comware.rs`：Comware 配置视图从 `full-support` **收紧**为 `capability-only`。

---

## 7. 真实浏览器验收（Chrome + 本次产物）

加载产物：`index-BZ8SIE6y.js` + `net_sim_bg-D0gLnDjw.wasm`（与 `web/dist` 同名同大小）；SW 已注销、caches 清空、带新查询参数导航。

| 项 | 结果 |
|---|---|
| `display current-configuration`（终端） | 提示语已分化：出现 `[netemu] 命令能力已确认；输出格式证据不足，不宣称与真机逐字一致`，**不再**出现"平台能力或输出证据不足"；输出含 `sysname` 与接口块 |
| 课程表"查看当前配置"行 | IOS `?`/待验证；VRP `✓*`/**能力已确认 / 输出待验证**/`证据: DocumentationOnly · 输出 Unverified`；Comware 同 VRP（原为 `✓`/完整支持） |
| `dis cur int g0/0/1` | 只返回 `interface GigabitEthernet0/0/1` + `ip address 10.1.1.1 24` + `quit`，**无其它接口块**（原 Too many parameters 消失） |
| `display current-configuration interface GigabitEthernet0/0/1` | 与缩写形式输出一致 |
| `Home` + 行首插入 | 键入 `isplay ip interface brief` → Home → 输入 `d` → 行显示 `<Router1>display ip interface brief`（提示符完整），回车输出接口表 |
| `←`×2 + `Delete`×2 | `display ip interface briefZZ` → 删掉两个 `Z` → 回车正常执行 |
| `←`×2 + `→` + 插入 | `abX` → 光标到 `a|bX` → 右移 → 输入 `Z` → `abZX` |
| 终端面板拖动 | 260 → 420/445，画布同步缩小，xterm 行数 13 → 24；刷新后保持；双击复位 260；上限 576（720×80%） |
| 控制台 | `Total messages: 0 (Errors: 0, Warnings: 0)` |

截图（仓库外，便于复核时查看；不入库）：`e:\网络命令\route1-demo.png`、`e:\网络命令\term-resize-demo.png`。

---

## 8. 已知边界与未验证项

| # | 项 | 说明 |
|---|---|---|
| 8.1 | 输出格式仍是子集 | 无 `#` 分隔、版本头、`sysname` 段、`return`；与官方示例的**结构**不同，只是字段级一致 |
| 8.2 | `interface` 参数范围 | 仅单参 `<name>`；裸 `interface`、`type number` 两段、`\| include`、`all`/`inactive` 未实现 |
| 8.3 | 不存在接口 | 返回空输出（不造厂商报错）；真实设备的具体提示文本未取得证据 |
| 8.4 | IOS 未升级 | `show running-config` 仍 `Unverified`，行为不变（测试已守护） |
| 8.5 | 长命令折行 | 行内编辑按"已绘制长度"退格，若命令行超过终端宽度折行，退格清行可能跨行错位——未测，属既有实现限制 |
| 8.6 | 多字节字符 | 光标按 UTF-16 码元移动，中文/emoji 组合字符可能出现半个字符的移动（命令本身为 ASCII，影响面小） |
| 8.7 | `huawei.rs`/`lib.rs` 本机 fmt | `rustfmt` 对本机这两个文件挂起，未做格式化校验（既有环境问题，已记录过） |

---

## 9. 声明

- **未提交、未推送**：`HEAD` 仍为 `9c81e42`，改动仅在工作区。
- 未删除/跳过/放宽任何既有测试；测试总数 356 → **357**（仅新增）。
- 未新增厂商错误文案；未把模拟器提示混入 `device_output`。
- 证据升级**只动了配置视图这一族**（VRP 有官方正文、Comware 沿用原有引用但补登输出维度），没有顺带提升 IOS 或其它 `PENDING_OUTPUT` 行；IOS 配置视图仍为 `pending-verification`。

## 10. 请复核方重点核对

1. **双维度口径**：VRP/Comware 配置视图现在的结论是"能力 `DocumentationOnly` + 输出 `Unverified` → `capability-only`"。请确认：① 这个标签是否足以表达"命令确实存在、但输出不保真"；② 课程表用半勾 `✓*` 是否会被误读为"部分支持"。
2. **`output: None` 的默认语义**：本次把"未单独声明输出证据"编码为 `None`（沿用能力口径、不额外告警），只对配置视图显式登记 `Unverified`。请确认这个默认是否过宽——是否应当反过来（默认 `Unverified`，只有显式声明才升）。
3. **Comware 的收紧**：`stage4a_profile_inspection_is_layered_pure_and_dual_channel` 原先把 Comware 配置视图算 `full-support`，现改为 `capability-only`。这是**收紧**，但确实动了既有断言，请确认可以接受。
4. **官方 URL 可复现性**：`support.huawei.cn` 的 HedEx 静态页是否在复核环境可访问；若不可访问，请以产品/版本 + 文档编号核对。
5. **接口过滤的裁剪规则**：以 `interface <canonical>` 头行到 `quit` 为块，是否覆盖 VLAN/区域等其它块类型（目前只对接口块有意义）。
6. **行编辑实现**：`drawn`/`cursor` 双状态是否还有未覆盖路径（如粘贴多字符中含控制字符、历史召回后再编辑）。

---

# 复核补修（2026-12-04）

> 本章节为复核方独立复核后的**追加**记录，不回写上面任何已有章节。凡与上文冲突处，以本章节为准。

## R1. 官方格式引文勘误

### R1.1 错误引文的实际位置

复核方指出的错误串 `interface [ interface-name | interface-type [ interface-number ] ]` 实际位于本包两处**代码注释**：

- `crates/cli-dialects/src/huawei.rs`：`display_branch` 中 `current-configuration` 的 `interface` 子节点注释；
- `crates/cli-dialects/src/lib.rs`：`cmd::show_running_config_if` 的文档注释。

本记录 §2.1 与 `change-audit-report-dual-dimension-2026-11-21.md` §2.1 当前转录的格式串已不含 `interface-name`；本次仍按官方正文重新核验，并以指导书 D1 规定的统一串覆盖上述两处注释与 `specs.rs` 的三行 `contract`。

### R1.2 本次实际访问到的官方正文（访问日期 2026-12-04）

| 页面 | 实际读到的 `interface` 分支 |
|---|---|
| AR 路由器命令参考（`EDOC1100331440/AZM10131`） | `interface [ interface-type [ interface-number ] ]`，完整格式另含 `controller` / `feature` / `filter` 等分支 |
| 数据中心交换机 URL（`EDOC1100331435/AEM10132`，正文引用 NetEngine AR600 系列文档） | 同上，`interface [ interface-type [ interface-number ] ]`，无 `interface-name` |
| 防火墙命令参考（`EDOC1100149308/AEJ0713J`） | `interface [ interface-type [ interface-number ] ]`，完整格式另含 `vsys` / `feature` / `filter` |
| CX110/CX31x 记录原引页（`EDOC1000053358/YEF0907R`） | 本次返回的是使用指南段，未含格式行；保留 §2.1 原转录 |

三份取得格式行的页面**均无 `interface-name` 分支**，且都写作两段式 `interface <interface-type> [<interface-number>]`。注释统一采用指导书给定的精简串：

```text
display current-configuration [ configuration [ configuration-type [ configuration-instance ] ] | interface [ interface-type [ interface-number ] ] | all | inactive ]
```

并写明：官方为两段式，本项目只支持单词形式 `interface <name>`（如 `g0/0/1`），**尚未经设备验证**。

### R1.3 对受影响表述的更正声明（追加声明取代，不改原文）

- **§3.3**：原文只写了物理口全名/缩写。现补充：`interface <name>` 同时支持**已存在的 SVI**（如 `Vlanif10`/`vlanif10`）；聚合口（Eth-Trunk 等）因全量视图尚未渲染其配置块，过滤返回空。单词形式仍未做设备验证。
- **§8.2**：原文“仅单参 `<name>`”继续成立；补充 SVI 已支持、聚合口过滤为空，以及官方为两段式而本项目未实现两段式这一既有边界。
- **W6（裁剪规则）**：仍以 `interface <canonical>` 头行到第一个 `quit` 为块，规则未变；SVI 块同样以 `quit` 结尾，已由新增测试逐行覆盖。
- **W7（长命令折行）**：上文 §8.5 / W7 所记“折行后行中编辑可能错位、未测”**已被本次 F3 修复取代**。新实现不再依赖 `\b \b`、`\x1b[C`、`\x1b[D` 跨折行边界，详见 R4。

## R2. 各文件修改摘要

| 文件 | 修改 |
|---|---|
| `crates/cli-dialects/src/huawei.rs` | 仅注释：`display current-configuration` 的 `interface` 子节点改为官方两段式格式 + 单词形式待验证说明 |
| `crates/cli-dialects/src/lib.rs` | `show_running_config_if`：由 `ifname::resolve`/`canonical` 改为 `ifname::resolve_if`，按 `IfRef` 生成头行；`Physical` 行为不变、`Svi` 用 `svi_canonical`、`Lag` 返回空并注明全量视图缺口；复用同一 `config_render` 结果裁剪，未新建渲染 |
| `crates/cli-dialects/src/specs.rs` | 三条 `.../current-configuration/interface` 规格行前的注释与 `contract` 改为官方两段式 + 单词形式待验证 + 聚合口块未渲染；能力证据保持 `DOC` |
| `crates/cli-dialects/tests/stage2c_flows.rs` | 新增 `vrp_config_view_interface_filter_covers_svi`；已按 `rustfmt` 排版 |
| `crates/cli-engine/src/spec.rs` | 仅去掉首行 UTF-8 BOM（首三字节恢复为 `2F 2F 21`） |
| `web/src/components/TerminalPanel.svelte` | F3：折行行中编辑改为按 `term.cols` + 提示符显示宽度整体重绘；F5：`?` 查询串改为 `buffer.slice(0, cursor) + '?'`，视觉插入 `?` 后恢复原缓冲区与原光标 |
| `docs/cli-fidelity/vrp-config-view-and-line-editing-record.md` | 仅追加本章节 |

未修改 `config_render.rs`、`ifname.rs`、其他接口命令参数、`sim-wasm`、IOS/Comware/TMOS 命令树、WASM API、`CourseView.svelte`、`i18n-dict.ts`、`sim.ts`。

## R3. F3/F5 实现要点

- `Editor` 新增 `prompt` / `promptW`；`displayWidth` 按 CJK 宽字符 2 列计算提示符宽度。
- `cellAt(pos, cols)` 把“光标前显示列数”映射为输入区内屏幕行/列（含“恰好落在行尾”的 pending-wrap 情形）。
- 行中编辑统一走 `redrawTo`：`\r` + `\x1b[<n>A` 回到输入区首行行首（**相对上移**，不读取 `buffer.active.cursorY`，避免异步渲染读到过期光标）→ `\x1b[J` 清到屏幕末尾 → 整体重写 `prompt + buffer` → 按目标行/列 `\x1b[<n>A`、`\r`、`\x1b[<col>C` 定位。
- 光标移动（←/→/Home/End）跨屏幕行时用 `\r` + 上下移动 + 绝对列定位，不再逐格发送 `\x1b[C/D`。
- `?`：先按 `buffer.slice(0, cursor) + '?'` 求帮助；视觉上把 `?` 插入光标处整行重绘（避免覆盖光标处字符）；帮助输出后恢复原 `buffer` 与原 `cursor` 并重绘。
- 行尾追加快路径保留；行尾与行中重绘后的 `drawn` 始终等于 `buffer.length`。

## R4. 新增测试

`crates/cli-dialects/tests/stage2c_flows.rs::vrp_config_view_interface_filter_covers_svi`：

- 真实 `Engine` + `Session` + VRP **交换机**，配置 `vlan batch 10`、`interface Vlanif10`、`ip address 192.168.10.1 24`；
- 全量视图含 `interface Vlanif10` 块；
- `display current-configuration interface Vlanif10` 与全量视图中该块**逐行相同**（含地址行与 `quit`），且不含 `interface GigabitEthernet`；
- `vlanif10` 小写输出完全一致；
- `Vlanif999` 输出为空、不含 `Error`；
- 过滤前后 `state_fingerprint` 不变，`state_changed == false`；
- 既有 `vrp_config_view_interface_filter_and_documented_evidence` 原样通过。

只做结构/逐行子集断言，未建立无设备样本的逐字黄金。

## R5. 真实浏览器验收

- 构建：本次 `pnpm --dir web run build` 与 `wasm-pack` 产物；`vite preview` 起在**新端口 4191**（新 origin，无旧 Service Worker / localStorage），页面实际加载 `index-59yv55X0.js`（917,543 B）与 `net_sim_bg-BOdbc1Eg.wasm`（2,330,526 B），与 `web/dist/assets` 同名同大小。
- 键盘：**全部按键经 Chrome DevTools Protocol `Input.dispatchKeyEvent` 发送真实键盘事件到 xterm**；只读结果从 xterm DOM 读取。
- 夹具：设备与 `Vlanif10`/`g0/0/1` 配置通过页面既有 WASM API 钩子 `window.__netemu`（`add_device` + `exec_command`）完成；双击画布开终端用真实鼠标事件。被验收的按键未用 API 代替。
- 窗口 1400×1000，`term.cols = 174`，提示符 `<Switch1>`（9 列），单元格宽约 7.79 px；另用“整行回绕首行长度”校准列数。

| # | 项 | 实测结果 |
|---|---|---|
| 1 | SVI 证据 | `display current-configuration interface Vlanif10` 输出含 `interface Vlanif10` / `ip address 192.168.10.1 24` / `quit`，无 `interface GigabitEthernet` |
| 2 | 长行编辑 | 输入 359 个 `a`（提示符+缓冲=368）→ 3 行；Home+插入 `X`（369）→ 3 行；End+Backspace（368）→ 3 行；跨折行 ←×3、→×1、Delete×1（367）→ 3 行；每次文本恰为 `prompt + buffer` |
| 3 | 边界矩阵（插入前长度 L） | L=173→插入后 174→1 行；174→175→2；175→176→2；347→348→2；348→349→3；349→350→3；全部文本一致 |
| 4 | 窄屏一致性 | 视口缩到 500 px：`cols = 62`；输入 `display current-configuration interface GigabitEthernet0/0/1`（提示符+命令=70）→ 2 行；Home+`X`+Backspace 后文本正确；回车只返回 `interface GigabitEthernet0/0/1` 块，不含 Vlanif |
| 5 | 列数变化后再编辑 | 恢复 174 列；输入 `abcdefghij` + Home + `W` → 1 行、文本 `Wabcdefghij`，无残留 |
| 6 | 面板拖动 | 260 → 380 px；拖动后点回终端做行中编辑 → 1 行、文本正确；双击复位 → 260 px |
| 7 | 光标处帮助 | 单按 `?` 与 `dis ip`+Home+`?` 的候选集合一致（system-view/ping/display/save/reset/quit/telnet/ssh/`<cr>`）；恢复为 `dis ip`，再输入 `X` 得 `Xdis ip`（光标在行首） |
| 8 | 行尾帮助回归 | `display ?` 恢复 `display `（尾随空格保留）；`dis?` 候选 `display`；`system-view?` 候选 `system-view` 且提示符仍为 `<Switch1>` |
| 9 | 系统视图/历史 | `system-view` 后提示符 `[Switch1]`，`?` 列出 `interface`/`return`/`undo` 等系统视图命令（`sysname` 在可视区上方，未滚入视口），提示符不变；执行 `display ip interface brief` 后 `?`、↑ 召回该真实命令而非帮助串 |
| 10 | 既有项回归 | `dis cur int g0/0/1` 与全名输出一致（块：`interface GigabitEthernet0/0/1` / `port link-type access` / `port default vlan 10` / `quit`，与全量逐行相同）；`abcZZ` + ←×2 + Delete×2 → `abc`；Home+`X` → `Xabc` |
| 11 | 通道/控制台 | `[netemu] 命令能力已确认；输出格式证据不足…` 独立成行，未混入设备文本；控制台错误 0 |

> 窄屏一步的脚本日志把 `expectRows` 用全宽 `cols` 计算，显示为 1；按 `cols=62` 正确计算为 `ceil(70/62)=2`，实测行数 2。
> 验收脚本与原始 JSON 报告保留在仓库外：`%TEMP%\netemu-verify\cdp.mjs`、`%TEMP%\netemu-verify\report.json`。

## R6. 六项门禁（真实输出）

独立 `CARGO_TARGET_DIR`，Rust 使用 `-j 1`：

| # | 命令 | 结果 |
|---|---|---|
| 1 | `cargo clippy --workspace --all-targets -j 1 -- -D warnings` | ✅ 0 warning / 0 error（`Finished dev profile`） |
| 2 | `cargo test --workspace -j 1` | ✅ **358 passed / 0 failed / 53 个测试二进制**（基线 357 / 53 → +1 新增测试，只增不减） |
| 3 | `cargo test -p cli-dialects --test stage3a_cmdmap stage3a_cmdmap_probe_rejected_rows -- --nocapture` | ✅ `TOTAL_ROWS=449 REJECTED=0` |
| 4 | `wasm-pack build crates/sim-wasm --target web --out-name net_sim --out-dir ../../web/src/wasm` | ⚠️ Rust→WASM 成功、wasm-bindgen 成功（`web/src/wasm/net_sim_bg.wasm` 2,330,526 B）；`wasm-opt` 仍报 `拒绝访问 (os error 5)`（已登记环境问题），**未关闭优化** |
| 5 | `npx --yes pnpm@10 --dir web run check` | ✅ 0 错误（`tsc --noEmit` exit 0） |
| 6 | `npx --yes pnpm@10 --dir web run build` | ✅ `index-59yv55X0.js` 917,543 B、`net_sim_bg-BOdbc1Eg.wasm` 2,330,526 B；保留既有 `>500 kB` chunk 警告；PWA precache 正常 |

格式：`rustfmt --edition 2021 --check` 对 `specs.rs`、`spec.rs`、`stage2c_flows.rs` 全部 exit 0；`huawei.rs`/`lib.rs` 沿用既有本机 `rustfmt` 挂起问题，未做格式化。

## R7. BOM 核验（13 个文件）

逐一读取首三字节，**均不是 `EF BB BF`**：

- `crates/cli-dialects/src/huawei.rs` → `2F 2F 21`
- `crates/cli-dialects/src/lib.rs` → `2F 2F 21`
- `crates/cli-dialects/src/specs.rs` → `2F 2F 21`
- `crates/cli-dialects/tests/prototype.rs` → `2F 2F 21`
- `crates/cli-dialects/tests/stage2c_flows.rs` → `2F 2F 21`
- `crates/cli-dialects/tests/stage4a_comware.rs` → `2F 2F 21`
- `crates/cli-engine/src/spec.rs` → `2F 2F 21`（本次去 BOM）
- `crates/sim-wasm/src/lib.rs` → `2F 2F 21`
- `web/src/components/CourseView.svelte` → `3C 73 63`
- `web/src/components/TerminalPanel.svelte` → `3C 73 63`
- `web/src/lib/i18n-dict.ts` → `2F 2F 20`
- `web/src/lib/sim.ts` → `2F 2F 20`
- `docs/cli-fidelity/vrp-config-view-and-line-editing-record.md` → `23 20 56`

## R8. 最终工作区与临时产物

- `HEAD` 仍为 `9c81e42abe1a9b600b0a774e32d37d2c62c90af0`；**未提交、未推送、未打 tag**。
- 已跟踪修改 **12 个文件**，未跟踪 **1 个**（本记录），与复核前一致；`git diff --stat`：12 files changed, 816 insertions(+), 43 deletions(-)（含原包与本次补修）。
- 未删除/注释/跳过任何既有测试，未放宽任何既有断言。
- 临时产物：删除本次创建的 5 个探查脚本与 12 个 Chrome 临时配置目录，已按文件系统核验不存在；保留 `%TEMP%\netemu-verify\cdp.mjs` 与 `report.json` 作为验收证据（同截图性质，不入库）。仓库内未新增临时文件；`web/dist`、`web/src/wasm` 为既有构建产物路径。

## R9. 声明

本次仅在既有未提交包上做 F1～F5 补修、新增 1 个 Rust 测试并复跑门禁；未扩大修复范围，未处理 Eth-Trunk 全量渲染、两段式接口写法或输出维度扩展等既有边界。现场与本章节交给复核方独立复核。

## R10. 复核方直接修复 N1（2026-12-04，经用户授权）

> 本节由复核方本人修改并验证，**不属于独立复核**。复核方独立复核 R1～R9 的结论：F1、F2、F4、F5 通过；F3 满足指导书条款，但发现下列残留缺陷 N1。用户要求复核方直接修复。

### R10.1 缺陷 N1

行尾恰好落在整行边界（提示符 + 缓冲区长度是 `cols` 的整数倍），且光标是经 `paint` / `freshLine` / End / `?` 等**定位**到该处（不是连续输入到边界）时，在行尾继续输入会覆盖屏幕上最后一个已显示字符；逻辑缓冲区正确，屏幕少显示一个字符，直到下一次重绘才恢复。

实测（修复前，121 列，提示符 9 列）：输入 112 个 `a` 后退格一次回到恰好填满整行，再输入 `Y`，首行最后一个 `a` 被 `Y` 覆盖且不换行。对照：连续输入 112 个 `a` 后直接输入 `Z` 显示正确。

根因：定位到边界后，真实光标停在最后一个已显示字符所在单元格上（非待换行状态），`insertAt` 仍走行尾快路径直接写字符。

### R10.2 修改

仅 `web/src/components/TerminalPanel.svelte` 的 `insertAt`（+7 行）：行尾落在整行边界时不走快路径，改走 `redrawTo` 整体重绘。整体重绘在“待换行”与“已定位”两种真实光标状态下都正确，因此未新增状态。其余文件未改。

### R10.3 验证

- `pnpm run check` exit 0；`pnpm run build` 通过：`index-DjO9YUbs.js`（917,600 B）、`net_sim_bg-BOdbc1Eg.wasm`（2,330,526 B，未变）。
- Rust 未改动：clippy、`cargo test`（358 / 53）、课程表 `449 / 0` 沿用本次复核的独立复跑结果。
- 浏览器（真实键盘事件，页面加载上述本次构建；视口 598×650，`cols = 82`，提示符 9 列）：

| # | 操作 | 结果 |
|---|---|---|
| 1 | 输入 73 个 `a`（恰好填满整行）后在行尾输入 `Q` | 首行不变，`Q` 出现在下一行 |
| 2 | 输入 74 个 `a`，退格一次回到边界，再输入 `Y`、`Z` | 首行不变，下一行依次为 `Y`、`YZ` |
| 3 | 边界处 End 后输入 `W` | 首行不变，`W` 出现在下一行 |
| 4 | 边界处按 `?`（帮助后恢复）再输入 `V` | 首行不变，`V` 出现在下一行 |
| 5 | 短行：`abcZZ` + ←×2 + Delete×2；Home + `x` | `<Switch1>abc`；`<Switch1>xabc` |
| 6 | 折行长行：100 个 `a`，Home + `x`、End + 退格、←×3 + Delete | 行数与文本均等于提示符 + 缓冲区，无残留 |
| 7 | 控制台 | 0 条消息 |

### R10.4 未验证项

- **窗口宽度变化时长行仍在缓冲区**：复核方的浏览器工具无法改变视口宽度，未能受控复现。期间窗口被外部从 960 缩到 598 时观察到过一次终端内容碎裂（行内只剩 2 个字符），重新加载后正常，原因未查明；不排除是 xterm 重排在该过渡状态下的既有行为。
- 工作区：`HEAD` 仍为 `9c81e42`，未提交、未推送；12 个已跟踪修改 + 1 个未跟踪记录，`git diff --stat` 为 +823 / −43。

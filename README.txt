HOI4 FleetForge 0.1.0
=====================

基于 Rust + egui + egui-material3 的 HOI4 海军编队外部 GUI 工具。
本工具按具体舰艇设计编队，不使用“角色”概念：
读取玩家拥有的现役舰船（不含生产线），按游戏本体 + 已启用 mod 的船体 / 模块 / 升级实际数值计算设计数值，
在可视化模板设计器中直接选择舰艇设计来规划舰队，导出 / 导入分享模板，模拟编队结果并另存为新存档。

许可证
------
本项目以 GNU Affero General Public License v3.0（AGPL-3.0-only）发布，详见 LICENSE 文件。
你可以再分发和/或修改本程序，但需遵守 AGPLv3 条款（包括向网络用户提供对应源代码的义务）。

安全承诺
--------
1. 原存档只读（mmap 映射），绝不覆盖原存档；输出路径等于原存档时直接拒绝。
2. 只替换相关玩家舰队块、战区引用与 navy_id 计数器；舰船块逐字节原样搬运且恰好一次。
3. 新存档先写同目录临时文件 -> 流式计算 SHA-256 -> 重新 mmap 解析并全量校验 -> 原子重命名；
   任何失败都会删除临时文件。
4. 写入前后复核原存档 SHA-256，确认原存档未被修改。
5. 不读取、不显示每艘舰船的耐久（strength）与所在位置（location）；这些字段只作为不透明字节随舰船块搬运。
6. 仅复用本次被替换的同名旧来源舰队 / 特遣队 ID（绝不复用未移除的保留舰队 / 特遣队 ID，
   避免 type-61 ID 冲突）；其余目标 ID 从全存档 max(type-61 ID)+1 起分配并自动跳过仍被占用的 ID；
   navy_id 提升到不低于全部 type-61 ID 的最大值。

便携目录
--------
HOI4 FleetForge.exe          主程序（由 target/release/hoi4-fleetforge.exe 改名得到）
resources/fonts/              思源黑体 SourceHanSansCN-Normal.ttf（界面中文字体）
resources/themes/             fleetforge.json（MD3 主题资源；实际界面配色由高对比度配色引擎生成）
resources/icons/              fleetforge.png（应用图标素材）
resources/licenses/           第三方组件与字体许可说明
userdata/                     用户数据：config.json、templates/（我的模板库）、game_data_cache.json、logs/
README.txt                    本文件
LICENSE                       AGPL-3.0 许可证全文

userdata/ 默认位于程序旁；若不可写会回退到 %LOCALAPPDATA%\HOI4 Fleet Forge\。
项目不内置任何预设模板；初始为空白模板，模板需要玩家自行设计并保存到“我的模板库”或导出分享。

使用流程
--------
0. 存档页：选择 .hoi4 存档并点击“读取存档”；首次使用可在“游戏数据”卡片确认游戏根目录与用户目录
   （含 dlc_load.json 与 mod/ 的目录）。读取后可点击“可用标签”切换玩家国家标签（如 GER）。
   执行流程只解析并显示当前玩家拥有的现役舰船（来自玩家舰队，不含生产线 / 其他国家舰船），
   只对玩家拥有的现役舰船所引用的设计进行数值评估与显示。
1. 编成工作台（左：舰船库）
   - “舰船设计”页签：列出当前玩家拥有的舰艇设计；每行显示平台/舰种、版本、现役数量与数值摘要，
     支持搜索与舰种筛选；点击行在最右栏顶部打开设计详情，可查看完整数值、模块清单与升级。
   - “现役编成”页签：按舰队 → 特遣队 → 舰船显示当前玩家的现役编成；支持搜索，点击舰船定位到对应设计。
2. 编成工作台（中：舰队设计器）
   - 新建 / 载入“我的模板库”中的模板、保存到“我的模板库”；模板名称、作者、版本、描述在“分享与导入”页编辑。
   - 可添加 / 快速复制 / 删除 / 上下移动战斗舰队与预备役舰队；为每支战斗舰队配置任务、交战规则、
     特遣队命名模板，以及若干“小队”。
   - 快速复制：舰队标题栏的“快速复制大队”会在当前舰队后插入完整副本并自动生成不重名的新名称
     （如“打击舰队 副本”、“打击舰队 副本 2”）；每个小队标题栏的“复制小队”会在当前小队后插入
     内容完全相同的小队副本。
   - 每个小队 = 1 支特遣队：模板中有几个小队就编成几支特遣队，**不会自动重复生成额外特遣队**。
     每个小队从玩家拥有的舰艇设计中选择设计并填写数量，行内显示平台/舰种、合并版本标记、现役数量、
     船体与数值摘要；小队必须凑满完整配额，否则该小队整队跳过并记录缺口（不编半队）。
   - 当某支战斗舰队的小队数量超过 10 个时，设计器与规划面板会提示用户确认（不阻止保存）。
   - 点击“添加小队”时默认复制前一小队的设计，可在此基础上继续调整。
   - 每个小队下方实时显示“具体舰船设计分配预览”：按当前存档与游戏/mod 数值模拟出的编成结果，
     点击卡片可在最右栏顶部选中该设计并查看详情。
   - 模板以可移植描述符保存设计（名称 + 船体 + 可选版本 + 数量），不写死设计 ID。
3. 编成工作台（右：设计详情与实时规划）
   - 右栏顶部为“舰船设计展示”：选中左侧舰船库或中间分配预览中的设计后，在此显示完整数值、
     模块清单与升级；未选中时显示操作提示。
   - 右栏内容可滚动；底部的“前往‘模拟与写入’ →”按钮固定在右栏最底层，不随内容滚动。
   - 实时显示战斗 / 预备役 / 合计数量、每支战斗舰队的已编成 / 请求小队数、逐小队设计缺口、
     预备役拆分结果、设计库存与占用进度条；占用只统计已编入战斗舰队的舰船，未占用的舰船自动
     进入预备役（因此进度条会随模板修改而变化）；修改模板后约 0.1 秒自动重新模拟（后台线程）。
4. 分享与导入
   - 导出单舰队模板 .fleet（UTF-8 JSON；小队以设计描述符保存舰艇设计，不写死设计 ID）。
   - 导出分享包 .fleetp（标准 ZIP：manifest.json + fleets/*.fleet，含 SHA-256 校验和）。
   - 导入 .fleet / .fleetp：校验格式版本、字段合法性、ZIP 路径穿越、条目数 / 解压大小上限、SHA-256、
     清单外文件等；分享包可预览后选择“载入并替换当前模板”或“加入我的模板库”。
5. 模拟与写入
   - 查看各舰队摘要与缺口、计划编成（按优先级与小队顺序）、每支特遣队的编队效果聚合数值
     （总防空 / 轻炮 / 重炮 / 鱼雷 / 反潜 / 探测 / 航速范围 / 造价）与逐舰分配明细。
   - 查看 ID 分配预览（复用 ID、新分配 ID 区间、navy_id 前后值）。
   - 指定输出路径（默认建议为源存档旁的 *_fleetforge.hoi4），点击“写入新存档（不覆盖原存档）”。
   - 写入结果会显示输出 SHA-256、原存档前后 SHA-256、被替换舰队、目标舰队结构与全部写后校验项。
6. 设置页
   - 选项说明采用可折叠区域（点击“选项说明 / 选项说明与示例”展开或收起），默认折叠以保持界面简洁。
   - 外观：暗色主题开关（MD3）。
   - 动态取色：可从图片或 Windows 桌面壁纸提取主色，生成高对比度的 Material Design 3 配色
     （主色、容器色、表面层级与描边，组件层次分明），并显示配色预览。
     支持“选择图片并取色…”、“从 Windows 桌面壁纸取色”和“清除动态取色”。
   - 舰船设计归并：“将库存中同一设计的不同版本视为同一设计”开关。开启后，名称相同（忽略末尾
     V1 / V2 等版本后缀）且船体相同的多个版本视为同一设计：库存舰船设计只显示一个合并项并累加
     现役数量；小队设计选择只列一个合并项；模拟时可以从该设计的全部版本中按“精锐优先”选船。
     “当前存档预览”可折叠展开，查看将被合并的版本组。
   - 数据目录：程序基准目录、用户数据目录、我的模板库、字体、主题、配置文件路径，
     以及“打开用户数据目录”按钮。所有设置立即生效并保存到 userdata/config.json。

数值与编队规则
--------------
- 船体基础数值：先取 archetype 原型数值（如 ship_hull_light 的 naval_speed），再按 parent 链从根到自身覆盖。
- 模块：累加 add_stats / multiply_stats / average_stats，最终 = (base + add + avg) × (1 + mult)。
- 数值引擎按 dlc_load.json 的加载顺序与 replace_path 只扫描白名单目录：
  common/units/equipment/ship_hull_*.txt、zz_*.txt 与 modules/*.txt；结果缓存到 userdata/game_data_cache.json
  （以文件路径 / 大小 / 修改时间签名判定缓存是否有效）。
- 平台/舰种推断（仅用于展示、舰种筛选与预备役水面/潜艇分组）：
  船体名 / 模块名含 submarine / carrier / battleship|battle_cruiser|_heavy / cruiser /
  destroyer|_light|_escort；核潜艇要求船体含 nuclear 或模块名含 nuclear_engine / nuclear_propulsion /
  nuclear_reactor（不含 ship_torpedo_sub_nuclear 这类核鱼雷）。
- 小队配额是具体舰艇设计（可含版本归并组）。设计描述符解析顺序：
  名称 + 船体 +（可选）版本 → 名称 + 船体 → 船体 → 名称；开启版本归并时按基础名称 + 船体匹配全部版本。
  找不到设计时该小队无法编成，并在缺口与警告中提示。
- 编队模拟：战斗舰队按模板优先级排序；舰队内按小队顺序依次编成；每个小队 = 1 支特遣队，不自动重复生成；
  每个小队必须凑满全部设计配额，否则整队跳过（不编半队、不部分占用），在缺口列表中显示第几小队缺哪个设计；
  同设计多个版本/舰船时按精锐优先：设计年份降序 → 版本降序 → 舰船 ID 升序；
  未使用的舰船进入预备役；预备役水面与潜艇分开，按上限平均拆分；
  默认任务 0=打击/破交（交战 2）、1=巡逻/侦察（交战 0）、8=预备役（交战 2）。结果确定、可重复、幂等。

文件格式
--------
.fleet：UTF-8 JSON，字段包含 format_version、name、author、version、description、kind（battle/reserve）、
        priority、mission、engagement_rule、squads（designs: [{name, hull, version, count}]）、
        tf_name_pattern、reserve_max_ships。
        squads 中的每一项对应 1 支特遣队（不自动重复）；designs 的每一项是具体舰艇设计描述符：
        名称、船体、版本（0 = 不限定版本）、数量，不保存设计 ID。
        旧版本模板中多余的 role / max_task_forces 字段会被忽略。
.fleetp：标准 ZIP（Deflate），包含 manifest.json（format_version、name、author、version、description、
        files: [{path, name, sha256}]）与 fleets/*.fleet。导入限制：最多 256 个条目、单文件解压 ≤512KB、
        总解压 ≤8MB、最多 128 个模板；拒绝绝对路径、盘符、..、重复条目、清单外文件与校验和不匹配。

限制与说明
----------
- 只整编当前玩家标签的 type-61 舰队；含旧式特遣队的舰队会跳过并给出警告，不会误删其舰船。
- 无法解析船体 / 模块的设计仍会显示在库存与设计详情中（数值可能不全），可在编队时选择使用。
- 游戏内顾问 mod 属于可选后续扩展，不包含在本 exe 中；纯游戏内脚本无法自动移动现有舰船。
- 建议先在存档副本上测试；工具不会修改原存档，但请在写入后确认新存档文件名再载入游戏。

构建与测试（开发者）
--------------------
环境：Rust stable（cargo/rustc），工作区成员：
  crates/hoi4-save      二进制存档 mmap 索引、分段重建、写后校验
  crates/hoi4-data      游戏与 mod 数据解析、船体继承、模块效果、平台推断
  crates/fleet-core     设计解析、编队模拟、ID 分配与安全写盘（模块化：model / resolver / simulate / plan）
  crates/fleet-format   .fleet / .fleetp 模型与导入导出
  crates/fleet-ui       egui + egui-material3 桌面界面（包名 hoi4-fleetforge）
命令：
  cargo test                          # 单元测试 + 真实 1938 存档回归测试（缺存档/游戏数据时自动跳过）
  cargo run -p hoi4-fleetforge        # 开发运行
  cargo build --release -p hoi4-fleetforge
  powershell -ExecutionPolicy Bypass -File .\package.ps1   # 打包到 dist\HOI4 Fleet Forge\

第三方组件
----------
egui / eframe / egui-material3（MIT OR Apache-2.0）、rfd（MIT/Apache-2.0）、image（MIT/Apache-2.0）、
zip（MIT）、serde（MIT/Apache-2.0）、memmap2（MIT/Apache-2.0）、sha2（MIT/Apache-2.0）、
Source Han Sans CN（SIL OFL 1.1）、Roboto / Material Symbols 字体（Apache-2.0，由 egui-material3 附带）。
详见 resources/licenses/NOTICE.txt。

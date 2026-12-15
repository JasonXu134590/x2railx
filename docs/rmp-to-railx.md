# RMP 转换为 RAILX 的详细过程

本文描述当前仓库的实际实现，适用于项目 `0.1.0`、原生文档模型 `railx.project` 第 4 版以及 RAILX/4 二进制容器。各项规则以文中链接的源码为依据；这里的“支持”表示能够转换为对应的原生对象，并不保证与 RMP 的画面逐像素一致。

## 1. 转换的整体思路

转换分为两个主要阶段：先理解 RMP 的图结构、组件属性和绘制方式，生成可编辑的 Railability 原生项目；再将原生项目分页、编码、压缩并封装为 `.railx` 文件。

```mermaid
flowchart TD
    A[RMP JSON 文件或标准输入] --> B[大小检查、UTF-8 解码、JSON 解析]
    B --> C[检查 graph、nodes、edges]
    C --> D[创建原生项目及统一 ID]
    D --> E[转换站点、虚拟节点、文字、图片和设施]
    E --> F[转换换乘连接及线段几何、绘制样式]
    F --> G[按主题分组、查找连通分量、重组线路]
    G --> H[生成区间覆盖、关联线路标识、计算画布]
    H --> I[规范化 railx.project v4]
    I --> J[CLI --json：输出原生 JSON]
    I --> K[快照分页与二进制值编码]
    K --> L[可选 zlib 压缩、CRC32、目录与提交尾部]
    L --> M[RAILX/4 文件]
```

转换结果中的站点、线路、文本、样式和连接仍是独立的原生对象。RMP 曲线会转换为端点相对的几何参数，不会把整张图栅格化，也不会把曲线采样点变成新的站点。

核心调用关系如下：

```text
CLI：main::run
  └─ import(bytes, name)
       ├─ parse_json_text
       └─ rmp::import_rmp
            └─ normalize_native
  └─ railx::encode(project) 或 serde_json::to_vec_pretty(project)

浏览器：app.js → worker.js → convert_rmp(bytes, name)
  ├─ import(bytes, name)
  └─ railx::encode(project)
```

浏览器与 CLI 共用同一套 Rust 导入和编码逻辑。入口分别见 [src/lib.rs](../src/lib.rs)、[src/main.rs](../src/main.rs)、[web/app.js](../web/app.js) 和 [web/worker.js](../web/worker.js)。

## 2. 输入读取与格式校验

公共入口 `import(bytes, name)` 按以下顺序处理输入：

1. 检查输入不超过 `128 × 1024 × 1024` 字节，即 128 MiB。
2. 将字节解码为 UTF-8；无效 UTF-8 会终止转换。
3. 去除文本开头的 BOM 字符 `U+FEFF`，解析 JSON。
4. 如果解析结果仍是字符串，最多再解析三次，兼容被额外 JSON 字符串包装的内容。
5. 要求最终 JSON 根值是对象。
6. 如果根对象存在 `schema` 字段，则拒绝转换，提示用户不要再次转换原生项目。这一判断只检查字段是否存在。
7. `import_rmp` 要求 `graph` 是对象，`graph.nodes` 和 `graph.edges` 是数组。

当前导入器没有根据 RMP 顶层 `version` 选择不同迁移流程，也没有把 `graph.options` 的有向图设置直接复制到原生项目；后续按实际节点、边及组件字段解释内容。

下面是后文使用的完整最小示例，可保存为 `example.json`：

```json
{
  "version": 78,
  "graph": {
    "attributes": { "name": "示例线路图" },
    "nodes": [
      {
        "key": "stn_a",
        "attributes": {
          "type": "shmetro-basic", "x": 0, "y": 0,
          "shmetro-basic": { "names": ["甲站", "Station A"] }
        }
      },
      {
        "key": "stn_b",
        "attributes": {
          "type": "shmetro-basic", "x": 100, "y": 0,
          "shmetro-basic": { "names": ["乙站", "Station B"] }
        }
      }
    ],
    "edges": [
      {
        "key": "edge_ab", "source": "stn_a", "target": "stn_b",
        "attributes": {
          "type": "simple", "style": "single-color",
          "single-color": {
            "color": ["demo", "1号线", "#123456", "#ffffff"]
          }
        }
      }
    ]
  }
}
```

节点的 `attributes.type` 决定从哪个同名子对象读取组件属性；边的 `attributes.type` 决定几何，`attributes.style` 决定绘制样式，两者互相独立。

## 3. 创建目标项目与分配 ID

导入器通过 [project::empty](../src/model/project.rs) 创建原生项目，再设置转换专用默认值。

| 原生字段 | 内容或用途 |
| --- | --- |
| `schema` / `version` | `railx.project` / `4` |
| `metadata.name` | 优先使用非空的 `graph.attributes.name`，否则使用传入的文件名 |
| `nodes` | 站点及虚拟节点 |
| `paths` | 重组后的铁路或地形路径 |
| `annotations` | 独立文本、线路标识、图片及设施图标实例 |
| `interchanges` | 显式站点换乘连接 |
| `stationStyles` / `pathStyles` | 可复用的站形与线路图层样式 |
| `pathOverrides` | 同一路径内部的区间几何、绘制属性差异 |
| `groups` | 每个主题的各个连通分量 |
| `icons` | 可复用设施图标定义 |
| `canvas` | 根据源节点位置重新计算的画布 |
| `toolbox` | 默认空对象；本转换流程没有导入工具箱业务数据 |
| `nextEntityId` | 后续新对象可使用的 ID |

转换默认背景为白色、线宽为 `5`、站点半径为 `4`、站点描边宽度为 `1.5`。主站名字号及行高默认 `12.67`，副站名默认 `6.67`。站名、普通标签、线路标识的文字光晕均设为 `0`，默认圆角设为 `0`，`automaticStationClusters` 设为 `false`，避免相邻站点被自动聚合。

源节点按数组顺序预留 ID：第一个为 `1`，第二个为 `2`，依此类推。导入器保存 `源 key → ID` 和 `ID → 坐标` 两张映射表。其他新实体从 `源节点总数 + 1` 开始统一递增分配 ID。

即使某个源节点最终被跳过，它仍占用预留 ID，所以结果中的 ID 可以不连续。原始字符串 key 和边 key 不会作为可逆映射表保存到输出文件。

## 4. 节点分类与转换

所有源节点都必须有唯一的字符串 `key`、非空字符串 `attributes.type`，以及有效数值 `x`、`y`。坐标必须有限，且任一坐标绝对值不超过 `1e9`。校验发生在分类之前，因此未知对象也不能缺少坐标。

导入器按以下优先级分派节点：

| 判定 | 转换结果 |
| --- | --- |
| key 以 `stn_` 开头，或组件 `names` 是数组且 key 不以 `misc_node_` 开头 | 站点 `nodes` |
| 不属于站点且 `type == virtual` | `station: false` 的虚拟 `nodes` |
| `image` | 图片 `annotations` |
| `facilities` | 支持的设施转换为 `icons` + `annotations` |
| `text` / `i18n-text` | 一行或多行文本 `annotations` |
| type 包含 `line-badge` | 线路标识 `annotations` |
| 其他 | 跳过，并累计对应类型的数量 |

这个顺序具有实际影响：例如不带 `misc_node_` 前缀且含有 `names` 数组的对象，会先被识别成站点。

### 4.1 站点与虚拟节点

站点直接保留 `[x, y]`，设置 `station: true`，把 `names[0]` 和 `names[1]` 分别写入 `name`、`secondaryName`；缺失或不是字符串时使用空字符串，其他语言项不导入。

站点与虚拟节点都写入 `visible` 和 `zIndex`：仅显式 `visible: false` 被隐藏，`zIndex` 缺省为 `0`。虚拟节点保留连接关系，但不添加站名及站点样式。

[store.rs](../src/rmp/store.rs) 先根据组件类型选择样式。同一项目可使用多个包。文件名和首个站点不决定全图的风格。按需写入包名、版本、资源键和实例参数，同类站点共享样式 ID。RMP 线宽基准为 5，站标大小与站名字号分别换算。项目默认关闭自动聚簇，防止相邻但无换乘关系的车站被合并。

| RMP 组件 | 转换结果 |
| --- | --- |
| bjsubway | 普通、换乘、暂缓开通与虚线站标，保留运营提示 |
| chengdurt | 方向、白点、换乘胶囊、共线双圆及蓉 2 号线刻度，读取线路标识的 content |
| gzmtr、foshan-metro-basic、guangdong-intercity-rwy | 广州地铁普通站、换乘编号、佛山站号、有轨电车及城际站 |
| hzmetro | 普通站、换乘站、旋转、杭海与绍兴线站标 |
| mtr | 换乘色带、轴向与机场、高铁、昂坪 360、迪士尼设施 |
| london-tube | 普通刻度、换乘圆、两种无障碍图形 |
| jr-east | 普通站、重要站及站台白圈，详见 4.3 |
| shmetro、shanghai-sub-rwy | 普通站、刻度站、换乘站和市域铁路站保留源站形与角度，站标置于可见线路上方。站名描边作为实例属性保留，包内默认值不变。上海图中的机场及铁路 2024 设施复用包内图标 |
| njmetro、tokyo-metro、mrt | 按支持的普通站与换乘组件选择南京、东京地铁、新加坡 MRT 样式 |

[numbering.rs](../src/rmp/numbering.rs) 在直线补站后按路径写入 `numbering.prefix` 和 `numbering.numbers`，保留前导零。换乘行优先匹配调色板和线路 ID，其次匹配颜色。广州同一路线的分支共享站号时只呈现一次。无边、无站名的广州 2024 编号牌在 20 单位内只有一个接线且无号的站名占位对象，并且所有编号对应线路均匹配时，合并到该站。同位且调色板相同的普通编号牌也可以并回无号车站。无法确定对应线路的独立编号不猜测归属。

[guangzhou.rs](../src/rmp/guangzhou.rs) 在直线补站前检查广州样式的负层级、未接线辅助对象。无站名、无编号的纯白遮罩不生成车站。白色站名占位和独立城际站名在 64 单位内只有一个匹配的无名接线站时并入该站，按两点坐标差补偿站名偏移。两座有轨电车站共用正中间的站名时保留两个站标。广州站标的绘制层级高于可见客运路径，合并编号牌时保留两者中更高的层级。

未匹配的站形来自 [station-layouts.json](../src/rmp/station-layouts.json)，由椭圆、圆角矩形等原生图层组成。目录包含北京、上海、杭州、苏州、广州、佛山、广东城际和重庆的若干组件类型；具体支持范围以目录中的完整类型名为准，并非对应城市的所有组件。

目录中 `$color` 描边替换为组件 `color[2]`。部分属性进一步修改外形：`isLoop` 设置 8×8 尺寸；`tram` 且存在 `stationCode` 时设置 14×7；`interchange: true` 增加一个较小的前景图层。`shmetro-int` 另行生成带宽高、旋转的圆角矩形，宽高限制到 `0.1～1000`。

图层数组序列化后作为去重键，相同站形共享一个 `stationStyleId`。不支持的专属站点类型仍保留名称和位置，使用基础站点近似，并生成转换说明。

未匹配的组件存在 `stationCode` 或 `transfer` 字段时会提示：编号、内嵌箭头及多色分区没有完整转换。北京组件还会按 `open == false`、`construction == true`、`outOfStation == true` 的优先级，把相应运营状态文字追加到副站名，再计算标签布局。

### 4.2 普通站名的排版换算

[labels.rs](../src/rmp/labels.rs) 将 RMP 的绘制基线换算为原生文本块的 `labelOffset`、`anchor`、`labelScale`，同时设置 `noLeader: true`。

处理顺序是：

1. 统计主、副站名的非空行数。
2. 根据当前组件类型读取布局配置，并应用属性变体，例如广州有轨电车、APM 或北京施工状态；不使用文件名、邻站或线路调色板推断站名布局。
3. 根据 `nameOffsetX`、`nameOffsetY`、主副行数和站形尺寸确定基础偏移。
4. 对上海 2020 基础站等专门分支，将 `rotate` 按最接近的 45°方向映射到八方向偏移；这里改变水平站名所在方位，不直接旋转文字。
5. 若 `preciseNameOffsets.x/y` 都是有效数值，覆盖前面的基础偏移，并使用其中的锚点。
6. 将源文字基线转换为原生文本块中心，计入原生最小 `1.16` 倍行距以及主副行数。
7. 对主站名第一条非空行的首尾空白估算宽度，补偿原生逐行去除空白带来的视觉位移。

支持压缩的目录组件使用 `stretch = clamp(scale, 0.5, 1)`，其他组件为 `1`。普通布局的统一缩放为：

```text
labelScale = 组件主字号 / 12.67 × stretch
```

因此普通站名的主副字号及两个方向使用统一比例；源格式中独立的主副字号和只沿水平方向压缩的效果会有近似。精确偏移也要经过文本块基线换算，不能将源 `preciseNameOffsets.y` 直接当成最终 `labelOffset.y`。

### 4.3 JR 东日本站点

[jr.rs](../src/rmp/jr.rs) 为同一张图的所有 JR 车站写入一份 [JR 东日本样式](../src/assets/store/jr-east.json)。每站通过 `styleParams` 指定站点类型、主站名方向、站外文字位置和缩放。转换后可直接在 Editor-Next 修改，普通站的竖排站名位于站点上方或下方时，副站名随之旋转 270°。深色站牌外的副站名保持横排。

- `jr-east-basic` 对应普通站，`important` 对应换乘站。`jr-east-imp` 对应换乘站，`mostImportant` 对应主要枢纽。保留源图的明确分类，不按停靠线路数重新判断。
- 普通站按 `lines` 和 `rotate` 将每个白圈转换为独立车站，最多 16 个。中心圈保留主副站名，其他圈默认不命名，可单独选择、移动或更换样式。没有中心圈时，独立站由最近的圈承载站名，已有连接的站则保留原位文字锚点。附加圈不自动生成停靠或换乘关系。源图指定的最小长度和横排左右侧主副站名同行选项按需加入共享样式。精确偏移作用于普通站主站名或深色站牌的外部副站名。
- 按 RMP 的 5 单位线宽调整比例，底板随站名伸缩。保留用于避让的空行和首尾空格，同行副站名另计主站名留白。45° 斜线按方向错开多行文字，站牌副站名支持角落定位。实际字宽受本机字体影响。

### 4.4 独立文本

`text` 读取 `content`；`i18n-text` 按 `contents.zh-Hans`、`contents.zh`、`contents.en` 的顺序查找。这里按键是否存在选择，优先键存在但内容为空或不是字符串时，不会继续寻找后一种语言。

文本按换行拆成独立、可编辑的注释对象。空白行不生成对象，但行号仍参与定位，因此保留空行间距。原始第 0 行使用源节点预留 ID，其余非空行使用新 ID。

设源位置为 `(x, y)`、旋转为 `θ`、从 0 开始的行号为 `r`：

```text
dy = 2 + r × lineHeight + baseline
行位置 = (x - dy × sinθ, y + dy × cosθ)
```

`fontSize` 默认 `16` 且最小 `0.1`，`lineHeight` 默认 `16`。`baseline` 根据 `dominantBaseline` 近似计算：

| 源基线 | baseline |
| --- | --- |
| `auto` / `alphabetic` | `-fontSize × 0.35` |
| `hanging` / `text-before-edge` | `fontSize × 0.4` |
| `text-after-edge` / `ideographic` | `-fontSize × 0.5` |
| 其他或未指定 | `0` |

`textAnchor` 的 `start`、`end`、其他值分别映射到水平锚点 `1`、`-1`、`0`。主文字样式的 `size` 为 `fontSize / 30`，颜色取 `color[2]`，并识别布尔值或特定字符串形式的粗体、斜体，以及数值不小于 `600` 的粗体字重。源字体名称没有在这个分支复制到目标。

### 4.5 图片与设施

图片通过组件 `href` 在顶层 `images` 数组中查找同 ID 资源，读取其 `base64` Data URI。支持的 URI 前缀为 `data:image/png;base64` 和 `data:image/jpeg;base64`，不下载外部图片。

[raster_asset.rs](../src/assets/raster_asset.rs) 从图片头部读取尺寸，要求宽高为正、像素总数不超过一亿，且 Base64 数据部分长度不超过 64 MiB。这里是尺寸识别，不是完整图像解码校验。资源缺失或尺寸识别失败会跳过图片并提示。

图片 `scale` 默认 `1`，有效范围为 `0 < scale ≤ 10000`。设缩放后的宽高为 `w、h`，原始位置为 `(x, y)`，旋转为 `θ`，原生图片中心为：

```text
centerX = x + w/2 × cosθ - h/2 × sinθ
centerY = y + w/2 × sinθ + h/2 × cosθ
```

输出保留 Data URI、宽高、旋转、可见性和层级，透明度截断到 `[0, 1]`。图片没有集中复制为输出端的 `images` 资源表，而是写入注释的 `image.source`。

设施支持以下映射，图标定义的宽度为 `25`，同一名称复用图标 ID：

| 源设施类型 | 原生 symbol / 名称 |
| --- | --- |
| 以 `airport` 开头 | `airport` / 机场 |
| 以 `railway` 开头，或 `hsr` | `train` / 铁路换乘 |
| `maglev` | `train` / 磁浮换乘 |

设施实例保留位置、可见性和层级，其他设施类型跳过。

### 4.6 线路标识

线路标识先按 `num → text → name → names[0]` 的顺序取得第一个存在的值，非字符串值转成 JSON 文本；结果为空字符串时跳过。背景取 `color[2]`，文字色取 `color[3]`，副文字取 `names[1]`。

[badges.rs](../src/rmp/badges.rs) 再执行组件专属换算：例如北京数字标识生成“11号线 / Line 11”，重庆标识调整中心位置，北京及广东城际标识调整左上锚点，JR 标识组合编号和线路名称，其他标识在 `tram: true` 时缩小文字。外形使用原生带底色文字近似。

线路生成后才进行关联：在颜色与背景色相同的路径中，选取“标识到该路径最近一个节点”的距离最小者，将其 ID 写入 `targetId` 并设 `removeBackdrop: true`。颜色比较忽略大小写；该算法没有计算到曲线的最近距离，也没有距离上限，没有同色路径时标识保持独立。

## 5. 线段与换乘连接的转换

以下主流程位于 [src/rmp.rs](../src/rmp.rs)。每条边必须有唯一字符串 `key`，并能通过 `source`、`target` 找到源节点。端点不存在会终止转换；端点存在但没有被保留为原生 `nodes` 时，跳过这条边。

### 5.1 显式换乘优先处理

以下样式的边，在两个端点都是站点时，直接转换为 `interchanges`：

```text
shmetro-virtual-int
gzmtr-virtual-int
mtr-paid-area
mtr-unpaid-area
london-tube-internal-int
london-tube-10-min-walk
chengdurt-outside-fare-gates
taipei-metro-out-of-station
taipei-maokong-gondola-transfer
```

连接保存端点、可见性和层级。伦敦地铁图的站内通道使用黑边白芯连接（类型 0），步行换乘及其他常规连接使用类型 1。原生换乘关系不能直接绑定线路样式，因此仅在路径对象上使用商店的连接线样式。

若上述样式连接的并非两个站点，例如连接虚拟节点的付费区边界，则继续走几何路径流程，输出为 `kind: terrain`。`river` 同样作为地形路径，其他普通边为 `kind: rail`。

### 5.2 主题与颜色解析

RMP 主题一般形如 `[城市标识, 线路标识, 线路色, 背景色]`。导入器按以下规则取主题：

| 样式 | 主题来源 |
| --- | --- |
| `sh-sub-rwy` | 固定上海市域铁路灰色主题 |
| `dual-color` | `colorA` |
| `generic` | 第一层的 `color` |
| 其他有 `color` 字段的样式 | 该字段 |
| 缺少 `color` 且配置目录提供 `theme` | 配置目录默认主题 |
| 其余缺少颜色的情况 | 灰色主题，并记录近似说明 |

取得的主题必须是至少四项的数组，且第 3 项是字符串，否则跳过该边。颜色辅助函数取第 3 项，读取失败时回退到 `#64748b`；这里没有进行完整 CSS 颜色合法性验证。

### 5.3 几何参数映射

| RMP `type` | 原生 `geometry.kind` | 主要参数 |
| --- | --- | --- |
| `simple` | `polyline` | `corner` 先设为 0；`offset` 在图层处理 |
| `diagonal` | `diagonal` | 斜向折线、方向、起终点偏移、圆角 |
| `perpendicular` | `orthogonal` | 直角折线、方向、起终点偏移、圆角 |
| `ro-perp` | `rotatedOrthogonal` | 旋转坐标系中的直角折线 |
| `ray-guided` | `intersectingRays` | 起终射线角度及偏移、圆角 |
| `bezier` | `quadratic` | `along`、`normal` |

普通路径分支中，其他几何类型和 `source == target` 的自连接边会被跳过。前面的站点换乘分支先返回，因此这项自连接过滤不适用于已生成的换乘连接。

通用字段映射如下：

- `startFrom == "to"` 转为 `reverse: true`。
- `offsetFrom`、`offsetTo` 默认为 `0`，写入 `offsetStart`、`offsetEnd`；对于反向的 `perpendicular` 和 `ro-perp`，先交换二者以适配原生约定。
- `roundCornerFactor` 写入 `corner`；斜向默认 `10`，其他类型默认 `18.33`，直线单独设为 `0`。
- 射线角度默认 `startAngle: 0`、`endAngle: 90`。
- 二次贝塞尔默认 `along: 0.5`、`normal: -0.35`。`sourceOffset`、`targetOffset` 不保留，存在时记录说明。

设端点为 `A=(ax, ay)`、`B=(bx, by)`，二次贝塞尔控制点为：

```text
dx = bx - ax，dy = by - ay
C = (ax + dx × along - dy × normal,
     ay + dy × along + dx × normal)
```

[native_geometry::resolve](../src/geometry/native_geometry.rs) 临时解析几何以校验坐标。斜向类型计算折点，旋转直角类型在旋转 45°的坐标系计算，射线类型求交点；射线近似平行时退化为直线。圆角用三次曲线近似，二次曲线也转换为三次形式进行自适应细分，细分深度上限为 `12`。

解析点必须有限且坐标绝对值不超过 `1e9`。如果所有解析点都落在两端点之间，并且到直线的距离小于 `1e-8`，则将几何简化为 `{"kind":"polyline"}`，便于不同源类型的直线合并。这些临时解析点不会进入原生 `nodes`。

### 5.4 线路绘制样式

[store.rs](../src/rmp/store.rs) 对明确命中的区间复用商店样式，包括伦敦双线、缆车、Thameslink 和 District 特殊区段、广州城际与环线、北京有轨电车、成都 S3 与蓉 2、杭海与绍兴线、港铁轻铁和马场支线、JR 常规及网纹线等。混合区间保留路径样式覆盖。描边合成和显式横向偏移从包内图层派生，保留原包资源供其他区间复用。

上海 sh1 等数字线路及 pjl 使用地铁样式，市域铁路使用包内市域铁路样式。china-railway 使用 shanghai/jsr 色板且连到上海车站时绑定金山铁路，同主题的纯辅助节点图例随正线转换。其他城市借用色板时保留通用铁路画法。磁浮的 dual-color 按通用双色线处理。

原生项目线宽设为 `5`，多个样式参数据此转换为相对单位。所有导入路径设置 `removeBackdrop: true`；生成的自定义 `pathStyles` 设置 `noBase: true`。

| 样式 | 转换规则 |
| --- | --- |
| `generic` | 每层宽度除以 5；保留透明度；round 端帽映射为 round，其他为 butt；正 dash 与 gap 分别除以 5 后写成字符串 |
| `dual-color` | 两层宽度均为 0.5，横向偏移分别为 -1.25、+1.25，颜色来自 colorA、colorB |
| `sh-sub-rwy` | 复用上海市域铁路样式 |
| 配置目录中的样式 | 根据目录生成一层或多层，替换 `$color`、`$background` |
| 其他样式 | 保留基础色及路径，必要时提示装饰简化 |

`generic` 每层的宽度必须处于 `[0, 10000]`、透明度必须处于 `[0, 1]`，否则终止转换。RMP/SVG 后画的层位于上方，而原生数组采用前景优先顺序，所以通用图层数组要反转。

[paint.json](../src/rmp/paint.json) 仅保留通用画法及尚无对应包的组件。已匹配的线路从商店样式包读取图层，缺省色板由 [store.rs](../src/rmp/store.rs) 补全。

直线 `simple.offset` 转为图层横向偏移，符号根据端点方向换算：水平线取 `sign(dx)`，其他线取 `-sign(dy)`，再乘源 offset，累加到每层已有 offset。这样不会移动站点自身坐标。

地形路径的路径级宽度为源样式 `width / 5`，默认 `1`；普通铁路路径级宽度为 `1`。源 `parallelIndex ≥ 0` 或非空 `reconcileId` 会触发说明：保留可转换的逐段偏移，但没有重建自动平行分配及跨区间拼接逻辑。非空且不为 `none` 的端点 `decoration` 不转换。

## 6. 将边重组为原生线路

RMP 的一条边只连接两个节点；原生 `paths` 可以包含连续的多个节点。导入器因此需要重建线路结构。

### 6.1 按主题分桶

普通边的分桶键为 `[完整主题数组, 是否地形]` 的序列化结果。因此颜色相同但线路标识不同的边不会直接合并，铁路和地形也不会混合。

双色边例外：将两种颜色转为小写并排序，以 `dual-color + 无序颜色对` 分桶，兼容同一双色组合使用不同调色板标识或相反颜色顺序的旧文件。每条边仍保留自己的实际图层颜色顺序。

### 6.2 查找连通分量

每个主题桶建立 `节点 ID → 相邻边索引列表`，把每条边同时登记到两个端点。线路重组把边视为可双向遍历的连接，源边方向通过几何反向换算处理。

使用显式栈查找连通分量，每个分量生成一个 `group`，命名为 `主题第 2 项 · 分量序号`。同主题但互不连接的区段进入不同分组。显式栈和后续迭代遍历避免长线路递归造成栈溢出。

### 6.3 选择路径边界并遍历

满足以下任一条件的节点是路径边界：

- 在当前主题桶内，关联边数量不等于 `2`，即端点或分岔点等。
- 恰好两条边，但两边 `visible` 或 `zIndex` 不同。

算法先从边界出发消耗尚未使用的边，再遍历剩余节点，以处理所有节点度数都是 2 的环路。沿途收集 `nodeIds` 和对应的原始边片段，返回起点或遇到下一个边界时停止；每条参与重组的边只使用一次。

```text
A — B — C                  → 一个 path，nodeIds = [A, B, C]

    C
    |
A — B — D                  → 以 B 为边界的三个分支 path

A — B — C — A              → 一个闭合 path，首尾 ID 相同
```

以上假定边属于同一个主题桶，且可见性和层级没有额外变化。平行边使用各自的边索引保留，不按端点对去重。

同一分量的第一条路径作为线路家族的父路径，其他路径写入 `parentId` 指向它；所有路径共享 `groupId`。第一条路径沿用分组名称，其余追加 `/ 分支序号`。

### 6.4 反向遍历时同步转换几何与图层

当遍历方向与源边方向相反，[sections::reverse_geometry](../src/geometry/sections.rs) 执行：

| 几何 | 反向变换 |
| --- | --- |
| diagonal / orthogonal / rotatedOrthogonal | 切换 reverse，交换起终点偏移 |
| intersectingRays | 交换起终角度及起终偏移 |
| quadratic | `along → 1 - along`，`normal → -normal` |
| polyline | 不需要转向参数变换 |

与此同时，所有图层的 `offset` 取负。几何与平行绘制必须同步反向，否则双色线或偏移线会在方向反转后移到错误一侧。

### 6.5 用区间覆盖保留局部差异

整条路径以第一条边的绘制属性、按遍历方向调整后的几何和样式作为默认值。之后逐段比较差异：

- 几何不同则写入区间 `geometry`。
- 比较 `color`、`width`、`removeBackdrop`、`cap`、`opacity`。
- 根据当前图层取得去重后的样式 ID，必要时写入区间 `styleId`；需要取消路径默认样式时使用 `styleId: 0`。

只有发生差异的片段才进入 `pathOverrides`，其中 `pathId`、`startNodeId`、`endNodeId` 指定作用范围。相邻且覆盖属性完全相同的片段合并为一个区间；遇到不需要覆盖的片段时结束前一个区间。

因此，“同一线路中途换几何或换描边”可以保留为一条路径中的区间差异，不必因为样式变化而增加站点或拆成多个独立线路。可见性和层级变化仍通过前面的路径边界处理。

## 7. 收尾、画布与转换说明

导入器完成路径后关联线路标识，再汇总说明。说明使用有序集合去重，跳过数量按类型累计，最终形成 `Imported { project, notes }`。`notes` 单独返回，不写入原生项目或 RAILX 文件。

画布根据全部已读取源节点的坐标范围计算，包括后来被跳过的对象位置：

```text
canvas.x      = minX - 80
canvas.y      = minY - 80
canvas.width  = max(maxX - minX + 160, 320)
canvas.height = max(maxY - minY + 160, 240)
```

没有源节点时保留默认 `1600 × 1000` 画布。这不是渲染后包围盒：长站名、图片宽高、旋转及曲线凸出部分没有纳入范围，也没有直接复制 RMP 原画布参数。

最后调用 `normalize_native`，确认 schema 和版本、补齐原生集合及默认字段，将 `nextEntityId` 调整到至少比现有最大实体 ID 大 1。该函数负责模型规范化，不是对所有实体引用和属性逐项进行完整 schema 校验。

## 8. 将原生项目编码为 RAILX/4

[RAILX/4 输出器](../src/storage/railx4.rs) 将模型的每个顶层字段保存为一个值页。每个页使用字典化二进制值编码，压缩可缩小的页，并记录载荷 CRC32 和原始值 SHA-256。目录包含布局、页面记录和项目摘要。文件只有一个提交，保留转换后的项目数据。

## 9. 浏览器与 CLI 如何交付结果

### 9.1 浏览器

页面接收单个选择或拖入的文件，检查文件大小，再通过 `file.arrayBuffer()` 读取。主线程将 buffer 以 transferable 方式交给模块 Worker，Worker 加载本地 WASM 并调用 `convert_rmp`。

Rust 返回 `{ bytes, notes }`，Worker 将输出 buffer 转回主线程。页面用二进制 Blob 创建下载链接，显示“转换完成”，并逐项列出说明。转换器没有上传地图内容的请求，运行时加载的是部署站点的脚本和 WASM 资源。

下载名去掉末尾 `.json`，替换路径分隔符和控制字符，再添加 `.railx`。用户取消或选择新文件时，页面终止旧 Worker、回收旧下载 URL，并通过任务代数防止过期异步结果覆盖新状态。

### 9.2 CLI

```sh
# 默认生成 input.railx，已有同名输出时拒绝覆盖
cargo run --release -- input.json

# 指定输出文件
cargo run --release -- input.json output.railx

# 查看中间原生项目，默认生成 input.railx.json
cargo run --release -- input.json --json

# 标准输入、标准输出；说明仍写到标准错误
cargo run --release -- - - < input.json > output.railx
```

CLI 最多读取 128 MiB 加 1 字节，以便公共入口识别超限。全部转换、编码成功后才创建输出文件；文件用 `create_new` 打开，避免覆盖已有内容。写入或同步失败时会尝试删除本次创建的不完整文件，错误打印到标准错误并以状态码 `2` 退出。

`--json` 输出的是转换后的 `railx.project` JSON，绕过分页和 RAILX 二进制封装，适合检查 ID、路径顺序、样式引用及区间覆盖。

## 10. 完整示例的转换结果

对第 2 节的两站一边示例，关键结果如下：

1. `stn_a`、`stn_b` 分配 ID `1`、`2`，保持位置 `(0, 0)`、`(100, 0)`。
2. 两站使用相同上海基础站形，复用 ID `3` 的站点样式。
3. 唯一主题只有一个连通分量，创建 ID `4` 的分组 `1号线 · 1`。
4. 创建 ID `5` 的路径，`nodeIds: [1, 2]`，颜色为 `#123456`，几何简化为 `polyline`。
5. 创建 ID `6` 的单色线路样式；本例没有区间差异，因此 `pathOverrides` 为空。
6. `canvas` 为 `{"x":-80,"y":-80,"width":320,"height":240}`，`nextEntityId` 为 `7`。
7. 默认输出再经分页及编码变成 RAILX/4；说明单独交给 CLI 或页面显示。

如果给线路增加第三站且主题相同、连接连续、可见性和层级不变，通常会得到 `[1, 2, 3]` 这样的单条路径。如果第三段更换主题，就会进入另一个主题桶；如果只改变同主题内的几何或图层，则可通过区间覆盖保留变化。

## 11. 错误、跳过与近似处理的边界

| 结果 | 典型情况 |
| --- | --- |
| 终止整个转换 | 文件超限、UTF-8/JSON 无效、根值不是对象、存在 schema 字段、缺少 graph/nodes/edges、节点或边 key 重复、无效坐标、端点不存在、解析几何越界、通用图层参数越界、图片缩放越界、编码大小超限 |
| 跳过对象或边并报告数量 | 未知普通对象、未知设施、缺失或不支持的图片、连接到未保留节点的边、无效主题、未知路径类型、普通路径自连接、空文本线路标识 |
| 保留对象并报告近似 | 未匹配的站形和字体、复杂换乘外形、未匹配的站点编号、部分独立字号和压缩、文字基线、曲线圆角、自动平行与跨段拼接、端点装饰、JR 网纹 |

输入中有边，但最终没有任何路径或换乘连接时，会额外提示“文件中的线段均未能转换”。空图本身不属于格式错误。

转换器只映射代码明确处理的字段，未读取的其他 RMP 元数据、编辑器状态及组件属性不会作为附加原始数据保存。因此生成文件适合继续编辑，但不能保证从输出无损还原原始 RMP。`notes` 也不是所有遗漏字段的逐项审计清单，部分内容会直接使用默认值。

## 12. 验证与维护入口

现有自动化验证可运行：

```sh
cargo test --locked
```

[tests/import.rs](../tests/import.rs) 覆盖主题身份、分岔、环路和平行边、万节点长链、未知对象提示、文字换行与旋转、组件局部布局、线路图层、图片坐标、虚拟节点付费区边界、禁止自动聚类及原生编码回读。[tests/cli.rs](../tests/cli.rs) 验证 JSON 与二进制输出一致、错误输入不产生输出、已有文件不被覆盖。

仓库另有可选的 [原生互操作验证](../verification/native/run.py) 与 [浏览器验证](../verification/browser/run.cjs)。前者要求显式提供本地 Railability 源码，后者需要已构建站点与浏览器；这些环境不属于转换器发布版的运行依赖，也不包含在普通 `cargo test` 中。

| 要修改的行为 | 首要源码位置 |
| --- | --- |
| 输入校验、WASM 接口 | [src/lib.rs](../src/lib.rs) |
| 节点分类、主题、拓扑重组、说明 | [src/rmp.rs](../src/rmp.rs) |
| 普通站名、站形配方 | [labels.rs](../src/rmp/labels.rs)、[station-layouts.json](../src/rmp/station-layouts.json) |
| JR 站点 | [jr.rs](../src/rmp/jr.rs) |
| 线路标识 | [badges.rs](../src/rmp/badges.rs) |
| 线路样式配方 | [paint.rs](../src/rmp/paint.rs)、[paint.json](../src/rmp/paint.json) |
| 几何解析与反向 | [native_geometry.rs](../src/geometry/native_geometry.rs)、[sections.rs](../src/geometry/sections.rs) |
| 原生项目模型 | [project.rs](../src/model/project.rs) |
| RAILX 容器与值编码 | [railx.rs](../src/storage/railx.rs)、[value_codec.rs](../src/storage/value_codec.rs)、[snapshot.rs](../src/storage/snapshot.rs) |
| 文件输入输出和下载 | [src/main.rs](../src/main.rs)、[web/app.js](../web/app.js)、[web/worker.js](../web/worker.js) |

涉及兼容实现和原生存储代码的来源与许可，参见 [THIRD_PARTY.md](../THIRD_PARTY.md)。

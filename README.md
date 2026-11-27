# keycap

终端里的真像素 3D 客制化机械键盘检测器。在支持图形协议的现代终端（Ghostty / Kitty / WezTerm / iTerm2）中直接以像素级软光栅渲染 CNC 阳极氧化铝外壳、凹面 PBT 键帽与逐像素下沉键程；在普通终端自动回退至立体半块字符 3D 模式，同时提供原始字节检测、全键覆盖率、NKRO、Chatter 连击诊断与实时物理合成轴音。

## 运行

```sh
cargo run --release                                # 自动检测像素 3D / 字符 3D + 75% + 9009 + Thock
cargo run --release -- --layout mac --theme hhkb   # Mac 75% + HHKB Braun 配色
cargo run --release -- --layout tkl --theme dolch  # TKL 87 + 深空灰 Dolch CNC
cargo run --release -- --render pixel              # 强制启用真像素 3D 渲染（或 unicode）
cargo run --release -- --sound clicky              # 青轴清脆手感音效（或 off 静音）
cargo run --release -- --hid                       # macOS 直接硬件 HID 捕获（需输入监控权限）
```

## 渲染引擎（真像素 3D + 立体字符双引擎）

- **真像素 PBR 3D 引擎**（Ghostty / Kitty / WezTerm 使用 Kitty Graphics Protocol 分块脏区更新；iTerm2 使用内联 PNG）：
  - **CNC 阳极氧化铝外壳**：抗锯齿圆角、拉丝金属渐变、外倒角高光、内凹定位板反倒角、激光雕刻铭牌、金属装饰条、嵌入式发光 `CAPS`/`NKRO` 玻璃灯珠与桌面柔和投影。
  - **立体 PBT 键帽**：四面梯形斜壁光照（左壁受光、右壁背光、高前裙边）、凹面指腹高光（空格键为微凸曲面高光）、`F`/`J` 立体定位横杠、抗锯齿双色注塑矢量刻字（含数字/符号双刻字与完整机械键盘图标）。
  - **60fps 局部脏区按压动画**：按下时键帽丝滑下沉进入暗色轴孔，底部投影收缩、环境光遮蔽变深、点亮微弱南向轴下灯晕，松开时经多帧弹簧回弹；每次仅重绘并传输受影响的 1~2 个图块，零闪烁、低开销。
- **立体半块字符回退引擎**（所有终端通用，按 `Ctrl+G` 可随时对比切换）：
  - 使用半宽斜壁（`▐`/`▌`）与梯形顶角（`▗`/`▖`）渲染立体键帽，按下时字符与键帽物理下沉一整格。
- **四套经典客制化配色**：`9009`、`dolch`、`hhkb`、`olive`。

## 检测能力

- **全键覆盖率追踪**：支持 `75`（84 键）、`60`（61 键）、`mac`（Mac 75% 符号）、`tkl`（87 键）四套配列；按过的键帽自动标记已通过，实时显示覆盖进度条与百分比。
- **真实按下/松开与 NKRO**：自动启用完整 Kitty Keyboard Protocol（`CSI > 15 u`），原生捕获真实按下/按住/松开、同时多键无冲（当前/峰值 NKRO）、独立左右修饰键与 Caps Lock；老终端自动回退定时行程动画。
- **macOS 硬件 HID 模式（`--hid`）**：通过 `IOHIDManager` 直接读取 USB/蓝牙键盘硬件 HID 键码。
- **Chatter 连击故障检测**：过滤系统 Repeat，对小于阈值（默认 `45ms`，可 `--chatter-ms` 配置）的异常二次触发立即标红告警，并统计单键按住时长与最短间隔。
- **零延迟物理合成轴音**（macOS CoreAudio）：`Thock` / `Clicky` / `Mute`，支持卫星轴大键更低沉共鸣与回弹声。

## 快捷键与鼠标操作

- 鼠标直接点击顶部按钮切换 **配列 / 配色 / 音效 / Pixel·ANSI / 重置**，也可直接点击或长按任意键帽（像素模式精确命中每一颗键帽）。
- 键盘控制（不占用正常测试键）：
  - `Ctrl+L` 切换配列 · `Ctrl+T` 切换配色 · `Ctrl+S` 切换轴音
  - `Ctrl+G` 实时切换真像素 3D / 字符 3D 模式
  - `Ctrl+R` 重置测试 · `Ctrl+Q` / `Ctrl+C` 退出

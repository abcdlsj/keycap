# keycap

终端键盘检测器。核心是一张可交互的模拟键盘：把真实按键渲染成键帽，
显示原始字节、修饰键状态和按键历史。

## 运行

```sh
cargo run --release                 # 默认 60%
cargo run --release -- --layout tkl # tenkeyless, 87 键
cargo run --release -- --help
```

`ctrl+c` / `ctrl+q` 退出。

## 布局

| 名称 | 配列 |
| --- | --- |
| `60` | 60%（默认） |
| `tkl` | tenkeyless, 87 键 |

布局按季度单位（1u = 4）存宽度，1.25/1.5/1.75/2.25/6.25u 无浮点误差。
每行被拉伸到相同单元格宽度，用整数累计取整分配，保证左右边缘严格对齐
（`render::tests::layout_rows_do_not_overlap_and_line_up`）。键帽尺寸自动挑选
能放下的最大格数，偏好更高的键帽（4 格高最接近真实比例）。

## 显示内容

- 键帽：普通键 / 修饰键 / 大键分三档灰阶，`▘▝▖▗` 象限块借背景色磨圆角
- 按下：键帽下沉一行并转为白底黑字，110ms 内渐变回静止灰
- 左上角为 shifted 字符，主字符居中
- 页脚：修饰键状态胶囊 + 最近 4 条事件（时间、按键、原始字节 hex）

## 输入层

不用 crossterm 的按键解析：键盘检测器必须显示键盘实际发来的字节。
`input.rs` 自己开线程读 `/dev/tty`（`libc::poll`，20ms 超时），
维护一个有状态解码器：SS3、CSI、tilde 形式、Kitty `CSI u`、Alt+key、控制字符。
孤立的 ESC 40ms 后判定为 Esc 键；残序列 250ms 后按未知字节显示。
启动时推送 `DISAMBIGUATE_ESCAPE_CODES`，退出时恢复终端（`Guard` 的 `Drop`）。

### 修饰键是推断出来的

页脚的 shift / ctrl / alt / super 胶囊只能从**当前这一下按键本身**推断：
按键字节里没有携带修饰键的独立信息。这意味着：

- 单独按 Shift，屏幕上没有任何反应——要等配合下一个键才点亮
- Caps Lock 完全没有胶囊：传统终端不会主动上报它，显示出来只是猜测

要真实上报修饰键（含 Caps Lock）需要设备层读键码，见下。

## 计划中

- 更多配列（75%、全尺寸、ISO）
- 设备层：读用户键盘的实际信号，而不是终端转发后的字节
  （macOS IOHIDManager / Linux evdev），作为独立子命令

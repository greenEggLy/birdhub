# BirdHub

BirdHub 是一款离线鸟类照片管理应用，使用 React、TypeScript、Tauri 和 SQLite 构建。

- 递归导入目录，保留原目录结构。同目录下同名的成片和 RAW 共享标注，优先显示成片。
- 查看 JPEG、PNG 和常见 RAW 的预览。支持缩放、拖动、批量标注、多鸟种和备注。
- 通过英文名和学名查找照片，导入带中文索引的本地扩展名录后还可以使用中文、拼音和首字母。「我的图鉴」默认展示已拍摄的鸟种，也可以查看完整分类树。
- 在本机备份、恢复图库，预览名录变更，回退到上一个已安装版本。

## 安装和首次使用

在 GitHub Releases 中下载与系统匹配的文件。Mac 版适用于 Apple 芯片，解压 ZIP 后将 BirdHub 放入「应用程序」。Windows x64 版使用安装程序。Mac 版使用临时签名，未经 Apple 公证。Windows 版未使用发布者证书签名。可在安装前将文件的 SHA-256 与同一版本的 `SHA256SUMS.txt` 核对。

应用内置 [AviList v2026](https://www.avilist.org/checklist/v2026/) 的 11,172 个鸟种，首次启动即可离线标注、搜索和浏览分类树。仓库中的 [基础名录](catalogue/avilist.tsv) 来自 AviList Core Team © 2026，按 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 提供，提取字段和改动见[名录声明](catalogue/NOTICE.txt)。

扩展名录可以补充中文、拼音、首字母和地区信息。在「设置 → 鸟种名录 → 选择名录文件」中打开已有的 BirdHub `taxonomy.db`，核对后确认。已有用户也可以从「设置 → 备份与恢复」恢复包含名录的 `.birdhub` 备份。升级前建议先导出一份备份。

BirdHub 保存原图路径。移动原目录或断开外接磁盘会影响预览。备份包含路径、标注、备注和名录，原始照片需要另行备份。请将备份保存在自己的设备上。

## 从源码构建

需要 Node.js 24、Rust stable、Python 3.12、CMake 和 C++17 工具链。macOS 需要 Xcode Command Line Tools。Windows 需要 MSVC C++ 构建工具、Windows SDK 和 WebView2。

```sh
npm ci
python tools/fetch_libraw.py
npm run desktop
```

首次构建需要联网获取依赖。LibRaw 源码会下载到本地 `.cache`，并按固定版本校验 SHA-256。离线准备源码时可使用 `python tools/fetch_libraw.py --archive <本地源码压缩包>`。图像处理组件说明见 [第三方声明](docs/image-processing-licenses.txt)。

在对应系统上运行 `npm run tauri -- build --ci --bundles app` 或 `npm run tauri -- build --ci --bundles nsis`。产物在 `src-tauri/target/release/bundle` 下。

## 基础名录和本地扩展名录

构建应用时自动从 `catalogue/avilist.tsv` 生成基础名录，可单独运行 `python -m taxonomy.public` 复现。生成器校验来源摘要，只读取这一份鸟种清单，输出到 `.cache/public/taxonomy.db`。发版检查会在新目录重建名录，逐字节核对安装包内的数据库。

本地扩展名录独立构建。输入格式见 [prepare.py](taxonomy/prepare.py)，结构定义见 [schema.sql](taxonomy/schema.sql)。请自行准备有权使用的扩展源文件和校对规则。这些文件只留在本机。

1. 使用 uv 管理 Python 依赖。根据 `taxonomy/prepare.py` 在本机准备原始清单，然后执行 `uv run --group refresh python -m taxonomy.prepare --raw <输入目录> --ebird <本地文件>`，生成 `data/sources/`。
2. 将本地规则保存为 `data/rules.json`。构建器使用 `species`、`higher_names`、`cn_crosswalk`、`readings` 和 `alternate_readings` 五个映射，未匹配的地区代码需要人工核对。
3. 运行 `uv run python -m taxonomy build`，检查本地质量报告，再通过应用导入 `data/taxonomy.db`。

## 测试和发布

```sh
node --experimental-strip-types --test tests/*.test.mjs
npm run build
cargo test --locked --release --manifest-path crates/preview/Cargo.toml
cargo test --locked --release --manifest-path src-tauri/Cargo.toml
```

测试使用内置基础名录、临时目录和模拟记录。在干净的检出目录中执行 `python tools/check_release.py v0.6.2` 检查提交范围、版本和资源配置。数据目录只应包含空的 `.gitkeep`。请勿将照片、缓存、数据库、备份、密钥或本地构建目录加入版本控制。

[发布流程](.github/workflows/release.yml) 由与应用版本一致的 `vX.Y.Z` 标签触发。两个系统分别构建并检查包内文件，均通过后再发布安装包及 SHA-256 校验文件。

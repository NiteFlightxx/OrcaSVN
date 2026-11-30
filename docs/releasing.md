# 正式发布

正式标签使用 `vX.Y.Z`；预发布标签使用 `vX.Y.Z-alpha.N`、`beta.N` 或 `rc.N`，见[预发布流程](prerelease.md)。不要移动已公开版本的标签。

## 发布前

将 `package.json`、`package-lock.json` 顶层及根包版本、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 的 OrcaSVN 包版本、`src-tauri/tauri.conf.json` 统一为正式版本。更新用户文档及 `docs/releases/vX.Y.Z.md`；发布流水线从该文件读取公开更新说明。

在项目根目录运行：

```bash
RELEASE_TAG=v0.6.3 node scripts/validate-release.cjs
npm run check
```

版本校验拒绝预发布标识、前导零、缺失或不一致的版本。截图日期、历史性能记录保留原始来源；新基准应记录提交、环境、测量边界和可重跑方法，不能把原生数据请求耗时当作桌面启动耗时。

确认发布范围并提交、推送到 `main` 后创建标签：

```bash
git tag -a v0.6.3 -m "OrcaSVN v0.6.3"
git push origin v0.6.3
```

## 自动流程

`.github/workflows/tauri-build.yml` 只处理正式标签：

1. 校验所有版本文件和发布说明，创建或复用 GitHub Release 草稿；已公开的同名版本拒绝重新发布。
2. Windows、macOS、Linux 安装 SVN 测试工具，运行 `npm run check`，打包并将安装包上传至同一个草稿。
3. 核对 Windows EXE、MSI、macOS DMG、Linux AppImage 和 DEB 已上传，随后公开为正式版并标记 Latest。
本 Fork 只发布到 `NiteFlightxx/OrcaSVN` 的 GitHub Releases，不执行原项目的 WinGet 发布任务，也不需要配置 `WINGET_TOKEN`。

Windows 固定使用 SlikSVN 1.14.5，核验 svn 与 svnadmin 后加入 PATH；正式版本生成 NSIS EXE 和 MSI。macOS 使用 `macos-latest` 的原生架构，当前为 Apple Silicon；Linux 使用 Ubuntu x64。

任一平台失败时，Release 保持草稿。可在 Actions 中重跑失败任务。已有标签但自动流程尚未触发时，在本仓库的 **Actions → Tauri Build → Run workflow** 选择 `main` 并输入已推送的正式标签。软件更新使用新的版本标签，已公开的版本保留原标签和附件。

## 发布后验证

检查 Actions 三平台检查、打包和公开步骤，以及 Release 的版本、说明、Latest 标记和实际安装包列表。本地检查和 CI 构建不能替代在各操作系统上安装、启动和真实仓库操作的验收。

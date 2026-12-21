# Elsewhere

[Set up Elsewhere Server on Ubuntu or Dokploy](deploy/README.md) to sync with an always-online computer without a graphical desktop.

<img src="elsewhere-logo.svg" alt="Elsewhere" width="72">

Elsewhere is a Rust desktop preview for keeping folders in sync across your computers. A workspace links **one local folder per participating computer**. Create another workspace to sync a different set of folders, even on the same computers.

## Install and update

Download the latest [stable release](https://github.com/berserker-glitch/Elsewhere/releases/latest). Run the current-user setup program on Windows, copy the Mac app from the DMG into a writable Applications folder, or make the Linux AppImage executable and keep it in a writable location. The preview has no Apple notarization or Windows publisher certificate. An operating system prompt may appear during installation.

Versions before 0.2.0 require a one-time manual upgrade. Quit the old app first. Devices, workspaces and preferences are kept in your local profile.

**Settings → Desktop → Automatic updates** is enabled by default. Elsewhere checks GitHub for stable releases at launch, when you reopen or restore the window, and when you turn updates back on. Reopening during a check, download, or pending installation keeps the current update in progress. If a check fails, reopen the window to retry. Updates are verified against the bundled public key and signed version. Leave Elsewhere minimized or in the tray with dialogs closed and settings saved. It waits for idle sync before installing and restarting in the background. Debug builds and test profiles skip update checks.

## Try the Windows preview

Open `target/release/elsewhere.exe` to run the built app directly, or use the x64 setup program in `target/release/bundle/nsis/`. The app uses Microsoft WebView2.

After the first launch, Elsewhere starts automatically when you sign in. Change **Settings → Desktop → Start Elsewhere at login** and select **Save changes** to turn this on or off for this computer. With **Keep running in the tray** enabled, automatic launches stay in the tray. Otherwise the main window opens. If you move the standalone EXE, quit the running copy and open it from its new location once to update the startup path.

**Start with disposable folders.** A workspace merges files in both directions, including future deletions. Keep an independent backup of important data.

1. Open Elsewhere on both computers. Give each computer a recognizable name in **Settings** and save the changes.
2. On the first computer, choose **Link a computer** and copy the private code. Keep the dialog open. The code expires after five minutes and can only be used once.
3. On the second computer, choose **Enter a code** and paste it. Check that the short verification codes match on both screens, then approve on the first computer. Linking alone shares no folders.
4. Choose **New workspace**, select a local folder and check the computers to invite. The workspace name defaults to your folder name. Review the local contents and the selected computers.
5. On each invited computer, open **Workspaces**, choose **Choose folder** and select a different local path. Review the folder before joining. Files unique to either side will be shared.
6. Open **Details → Sync options and recovery → Notify when ready** to request one alert when the selected computer catches up. The request lasts until the app quits.

**Workspaces** lists each folder and its sync status by device. **Computers** shows which folders you share with each machine. Click **Share folder** there to invite it to an existing workspace or create a new one. For a linked server, choose **Set up folder** on this computer, then **Create and sync**.

Starting with 0.3.1, participating devices exchange folder names for display. Desktop parent paths stay private. The standard container shows its folder under `/sync`. Offline names are last known. Older versions can still sync but may not show remote folder names.

Direct connections are the default. Use a reachable local network or an existing VPN. To use Iroh discovery and relay services across networks, enable **Internet discovery and relays** in Settings on each computer, save and restart. The services can see connection metadata. File transfers are encrypted. A computer that has the latest version needs to be online to supply it.

## What stays local

Each workspace has an optional shared UTF-8 `.ignore` file at its root. The editor accepts Git-style rules and can test a relative path against unsaved changes. Append a slash to test a directory. For example, these rules exclude build outputs and logs except for `keep.log`.

```gitignore
node_modules/
target/
*.log
!keep.log
```

Starting with 0.4.0, Elsewhere also reads `.gitignore` in the workspace root and its subfolders automatically. For example, `web/.gitignore` containing `node_modules/` skips dependency folders under `web` without affecting sibling projects. The preview and index skip the entire matching directory. No Git installation or generated `.ignore` file is needed.

- Git patterns are relative to the file that defines them. A more specific Git rule can override a parent pattern, but an excluded parent directory stays excluded. The workspace `.ignore` can always exclude additional paths.
- Elsewhere uses the patterns for all files, including Git-tracked files. It does not read global Git settings or rules above the workspace. Use regular UTF-8 rule files up to 64 KB each.
- Click the skipped count for examples or use **Ignore rules → Test a path** to see which file supplied a rule. Existing copies stay in place when you add exclusions.
- A `.gitignore` normally syncs like any other file. Editing or removing one can make previously ignored files eligible to sync automatically. Put sensitive exclusions in the shared root `.ignore`, whose incoming changes are reviewed if they can widen access. Update every device before relying on Git exclusions.

- The private `.elsewhere` directory holds the folder identity, partial downloads and recovery copies. Leave it in place. Open **Details → Sync options and recovery → Recovery** for saved copies. Check disk usage regularly because recovery has no automatic retention limit yet.
- Elsewhere preserves concurrent versions and holds batches of 50 or more missing paths for review. If a volume disappears or its identity changes, reconnect the correct folder before rescanning.
- The preview supports ordinary files and directories. It skips links and junctions. Incompatible names, permission errors or case collisions can interrupt a scan. Avoid live databases, virtual machine disks and folders managed by other sync tools.
- Closing the window keeps the engine in the tray by default where supported. Use **Quit Elsewhere** to stop it. Pause blocks transfers for that workspace. Unlinking keeps existing files.

## Keyboard shortcuts

| Action | Windows and Linux |
| --- | --- |
| Search workspaces and commands | Ctrl+K |
| New workspace | Ctrl+N |
| Link a computer | Ctrl+L |
| Workspaces, computers, activity | Ctrl+1, Ctrl+2, Ctrl+3 |
| Settings | Ctrl+, |
| Toggle sidebar | Ctrl+\ |
| Back and forward | Alt+Left, Alt+Right |
| Save ignore rules | Ctrl+Enter |
| All shortcuts | ? |

Use Command in place of Ctrl on macOS.

## Build and test

The project uses Rust 2024, Tauri 2, React and TypeScript. Install a current stable Rust toolchain, Node.js 22 and the Tauri build prerequisites for the target OS. Run these commands from the project root.

```sh
npm ci
cargo test --workspace
npm run package -- --bundles nsis
```

The last command produces the Windows installer. For a desktop executable without an installer, use `npm run package -- --no-bundle`. The app embeds the compiled frontend. These build commands do not start a development server.

To build a universal DMG on a Mac with Xcode Command Line Tools, run the following from the project root.

```sh
npm ci
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm run package -- --target universal-apple-darwin --bundles dmg
```

Find the disk image in `target/universal-apple-darwin/release/bundle/dmg/`. Drag Elsewhere into Applications before opening it so the login item uses the installed path. Allow local network access when prompted to connect to nearby computers.

The integration tests use isolated encrypted peers, temporary profiles and local folders on one machine. They cover pairing and cancellation, separate memberships, offline conflicts, ignore rules, deletion review, missing folder identity, transfer interruption and prioritization of small changes. Real network speed, power consumption, macOS and Linux desktop behavior still need hardware testing.

The original [product brief](Elsewhere.md) describes the longer-term design and performance targets. The [interactive prototype](work/elsewhere-sync.html) simulates two workspaces with different members.

## Publish a stable release

Start from a clean, up-to-date `main` branch. Replace 0.2.1 with the next stable version.

```sh
node scripts/release.mjs prepare 0.2.1
git diff
git add Cargo.toml Cargo.lock package.json package-lock.json src-tauri/tauri.conf.json
git commit -m "Prepare Elsewhere 0.2.1"
git push origin main
git tag -a v0.2.1 -m "Elsewhere 0.2.1"
git push origin v0.2.1
```

Only a matching stable version tag on a commit in main triggers publication. GitHub Actions tests and builds on Windows, macOS and Linux. A separate job signs the installers and updater packages, verifies them with Minisign and prepares the release manifest. The release stays private as a draft until all files have uploaded. Re-run a failed job from Actions after a transient failure. Publish fixes with a higher version.

Keep the original Tauri signing key backed up securely. The `release-signing` GitHub environment needs the `TAURI_SIGNING_PRIVATE_KEY` secret and should allow only release tags. Never commit private keys. Replacing a lost key requires users to install a new trusted build manually.

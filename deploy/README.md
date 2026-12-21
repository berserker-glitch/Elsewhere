# Elsewhere Server

Run a headless peer on an x86-64 Ubuntu VPS. The only published port is UDP 43127. Use a stable public IPv4 address and allow inbound UDP on this port. No domain, HTTP route, GitHub credentials or public admin service is needed.

## Dokploy

Create a Docker Compose service with the raw contents of [compose.yaml](compose.yaml). Set three environment variables in Dokploy before deploying.

- `SERVER_IPV4` is the VPS public IPv4 address.
- `VERSION` is the release number without the v, for example `0.4.0`.
- `SERVER_SHA256` is the 64-character hash for `Elsewhere_0.4.0_server_linux_amd64` in the corresponding GitHub release's `SHA256SUMS`. Match the filename to your selected version.

The image build checks the downloaded binary against that hash. The server runs as UID 10001 with a read-only system image, a 768 MiB memory limit and a two-CPU limit. The profile volume holds the device identity and sync index. The workspaces volume holds the synced folders and recovery data. Keep both volumes on upgrades. Back them up together while the service is stopped. Monitor disk usage, including hidden recovery copies.

For upgrades, update both version and checksum, then rebuild and deploy without replacing either volume. Desktop automatic updates do not modify the VPS.

Both the server and desktop follow nested `.gitignore` files starting in 0.4.0. The next scan applies the exclusions and leaves existing copies on disk. A paused workspace stays paused until you resume it.

To deploy directly from source before a release is available, replace the entire `build` section in the Compose file with the following, substituting a reviewed full Git commit ID. This mode only needs `SERVER_IPV4`. Change the commit ID to upgrade.

```yaml
    build:
      context: https://github.com/berserker-glitch/Elsewhere.git#COMMIT_ID
      dockerfile: deploy/Dockerfile
```

## Pair a computer

1. Open the running **elsewhere** container's terminal in Dokploy with `/bin/sh`. Run `elsewhere link`. Keep the single-use code private. It expires after five minutes.
2. On the desktop choose **Computers → Link a server**, paste it and click **Request link**. Leave the verification screen open.
3. In the terminal run `elsewhere status`. Compare both groups of four characters. Only if they match, run the displayed `elsewhere approve` command within two minutes. Otherwise run `elsewhere reject`.
4. In **Computers**, click **Share folder** next to **Ubuntu VPS**. Select an existing workspace you own or create a new one.
5. In **Workspaces** or **Computers**, choose **Set up folder** beside the server and enter a new name such as `projects`. **Create and sync** links it to `/sync/projects`. Changes and deletions sync in both directions. Start with disposable files.

Pairing authorizes the computer to create new folders inside the server sync root. The desktop cannot browse existing server directories. To merge an existing folder, check its contents and the invitation in `elsewhere status`, back it up, and use `elsewhere join WORKSPACE_ID projects --merge` in the terminal. The folder must be a real direct child of `/sync`. To use an existing host directory, mount just that directory at `/sync/projects` and grant UID 10001 read and write access. Do not mount the Docker socket or live database data.

For a pending invitation, `elsewhere join WORKSPACE_ID` creates a fresh folder with the workspace name. Run `elsewhere help` for pause, resume, unlink and review commands. The CLI uses a private Unix socket. Clients on v0.2.0 can use `elsewhere join WORKSPACE_ID projects` in the terminal instead of the new desktop control.

## Standalone Linux

Use the same release binary on x86-64 Ubuntu 24.04. Verify its hash and signature before installation. Install it as `elsewhere` with executable permissions. Run under a dedicated unprivileged account with separate writable directories for `ELSEWHERE_DATA` and `ELSEWHERE_ROOT`. Set `ELSEWHERE_ADDRESS` to the public IPv4 address and port, then run `elsewhere serve`. Run CLI commands as the same user with the same profile directory.
